//! Team directory, member status and role assignment. The owner is untouchable.

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{invitations, perm, Staff};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    modules::{audit, identity::sessions},
    shared::pagination::{self, Page, PageQuery},
};

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: Uuid,
    pub display_name: String,
    /// Only included for the owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    pub status: String,
    pub owner: bool,
    pub role_ids: Vec<Uuid>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/members", tag = "team",
    operation_id = "listMembers",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<Member>), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<Member>>, ApiError> {
    if !staff.owner {
        staff.require(perm::TEAM_READ)?;
    }
    let (limit, after) = query.parts()?;
    let items: Vec<Member> = sqlx::query_as(
        "SELECT m.id, u.display_name, CASE WHEN $4 THEN u.email END AS email, m.status,
                m.system_owner AS owner,
                ARRAY(SELECT role_id FROM member_roles r
                      WHERE r.business_id = m.business_id AND r.membership_id = m.id) AS role_ids
         FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.business_id = $1 AND ($2::uuid IS NULL OR (m.created_at, m.id) >
               (SELECT created_at, id FROM memberships WHERE business_id = $1 AND id = $2))
         ORDER BY m.created_at, m.id LIMIT $3",
    )
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .bind(staff.owner)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |m| m.id)))
}

/// Locks the target; foreign or unknown IDs are `NOT_FOUND`, the owner is `FORBIDDEN`.
async fn lock_non_owner(
    conn: &mut PgConnection,
    business_id: Uuid,
    membership_id: Uuid,
) -> Result<Uuid, ApiError> {
    let target: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT user_id, system_owner FROM memberships WHERE business_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(business_id)
    .bind(membership_id)
    .fetch_optional(conn)
    .await?;
    match target {
        None => Err(ApiError::NotFound),
        Some((_, true)) => Err(ApiError::Forbidden),
        Some((user_id, false)) => Ok(user_id),
    }
}

#[derive(Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum MemberStatus {
    Active,
    Suspended,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusRequest {
    status: MemberStatus,
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/members/{id}/status", tag = "team",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = StatusRequest,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn set_status(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath(path): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<StatusRequest>,
) -> Result<StatusCode, ApiError> {
    let id = path.1;
    staff.require(perm::TEAM_MANAGE)?;
    staff.require_owner()?;
    let mut tx = state.pool.begin().await?;
    let user_id = lock_non_owner(&mut tx, staff.business.id, id).await?;
    let status = match body.status {
        MemberStatus::Active => "active",
        MemberStatus::Suspended => "suspended",
    };
    sqlx::query(
        "UPDATE memberships SET status = $3, updated_at = now() WHERE business_id = $1 AND id = $2",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(status)
    .execute(&mut *tx)
    .await?;
    if matches!(body.status, MemberStatus::Suspended) {
        sessions::revoke_user(&mut tx, user_id).await?;
    }
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "member.status_changed",
        "membership",
        id,
        json!({ "status": status }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RolesRequest {
    role_ids: Vec<Uuid>,
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/members/{id}/roles", tag = "team",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = RolesRequest,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn set_roles(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath(path): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<RolesRequest>,
) -> Result<StatusCode, ApiError> {
    let id = path.1;
    staff.require(perm::ROLES_MANAGE)?;
    staff.require_owner()?;
    let mut role_ids = body.role_ids;
    let mut tx = state.pool.begin().await?;
    lock_non_owner(&mut tx, staff.business.id, id).await?;
    invitations::check_roles(&mut tx, staff.business.id, &mut role_ids).await?;
    sqlx::query("DELETE FROM member_roles WHERE business_id = $1 AND membership_id = $2")
        .bind(staff.business.id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO member_roles (business_id, membership_id, role_id)
         SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(&role_ids)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "member.roles_changed",
        "membership",
        id,
        json!({ "roleIds": role_ids }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub protected: bool,
    pub permissions: Vec<String>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/roles", tag = "team",
    params(("slug" = String, Path)),
    responses((status = 200, body = Vec<Role>), (status = 403, body = ErrorBody)))]
pub async fn roles(
    State(state): State<AppState>,
    staff: Staff,
) -> Result<Json<Vec<Role>>, ApiError> {
    staff.require(perm::ROLES_MANAGE)?;
    staff.require_owner()?;
    let roles = sqlx::query_as(
        "SELECT r.id, r.name, r.description, r.protected,
                ARRAY(SELECT permission_key FROM role_permissions p
                      WHERE p.business_id = r.business_id AND p.role_id = r.id
                      ORDER BY permission_key) AS permissions
         FROM roles r WHERE r.business_id = $1 ORDER BY r.name, r.id",
    )
    .bind(staff.business.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(roles))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PermissionInfo {
    pub key: String,
    pub description: String,
    pub owner_only: bool,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/permissions", tag = "team",
    params(("slug" = String, Path)),
    responses((status = 200, body = Vec<PermissionInfo>), (status = 403, body = ErrorBody)))]
pub async fn permissions(
    State(state): State<AppState>,
    staff: Staff,
) -> Result<Json<Vec<PermissionInfo>>, ApiError> {
    staff.require(perm::ROLES_MANAGE)?;
    staff.require_owner()?;
    let list = sqlx::query_as("SELECT key, description, owner_only FROM permissions ORDER BY key")
        .fetch_all(&state.pool)
        .await?;
    Ok(Json(list))
}
