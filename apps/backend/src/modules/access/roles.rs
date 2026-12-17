//! Custom roles (owner only). Reserved permissions are never grantable, and changes
//! apply to live sessions because permissions are read on every request.

use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{members::Role, perm, Staff};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath},
    },
    modules::audit,
    shared::validate::Errors,
};

/// On update, absent fields are unchanged.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RoleRequest {
    name: Option<String>,
    description: Option<String>,
    permissions: Option<Vec<String>>,
}

async fn find(conn: &mut PgConnection, business_id: Uuid, id: Uuid) -> Result<Role, ApiError> {
    Ok(sqlx::query_as(
        "SELECT r.id, r.name, r.description, r.protected,
                ARRAY(SELECT permission_key FROM role_permissions p
                      WHERE p.business_id = r.business_id AND p.role_id = r.id
                      ORDER BY permission_key) AS permissions
         FROM roles r WHERE r.business_id = $1 AND r.id = $2",
    )
    .bind(business_id)
    .bind(id)
    .fetch_one(conn)
    .await?)
}

/// Locks an editable role: foreign IDs are `NOT_FOUND`, system roles `FORBIDDEN`.
async fn lock(conn: &mut PgConnection, business_id: Uuid, id: Uuid) -> Result<(), ApiError> {
    let protected: Option<bool> = sqlx::query_scalar(
        "SELECT protected FROM roles WHERE business_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(business_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    match protected {
        None => Err(ApiError::NotFound),
        Some(true) => Err(ApiError::Forbidden),
        Some(false) => Ok(()),
    }
}

async fn save(
    state: &AppState,
    staff: &Staff,
    id: Option<Uuid>,
    body: RoleRequest,
) -> Result<Role, ApiError> {
    staff.require(perm::ROLES_MANAGE)?;
    staff.require_owner()?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    if let Some(id) = id {
        lock(&mut tx, business_id, id).await?;
    }
    let current = match id {
        Some(id) => Some(find(&mut tx, business_id, id).await?),
        None => None,
    };
    let mut errors = Errors::default();
    let name = match body.name {
        Some(name) => errors.text("name", &name, 80),
        None => current.as_ref().map(|r| r.name.clone()).unwrap_or_default(),
    };
    if name.is_empty() && current.is_none() {
        errors.add("name", "required");
    }
    let description = match body.description {
        Some(text) if text.trim().is_empty() => String::new(),
        Some(text) => errors.text("description", &text, 500),
        None => current
            .as_ref()
            .map(|r| r.description.clone())
            .unwrap_or_default(),
    };
    let permissions = body.permissions.map(|mut keys| {
        keys.sort_unstable();
        keys.dedup();
        keys
    });
    if let Some(keys) = &permissions {
        let grantable: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM permissions WHERE key = ANY($1) AND NOT owner_only",
        )
        .bind(keys)
        .fetch_one(&mut *tx)
        .await?;
        if grantable != keys.len() as i64 {
            errors.add("permissions", "not_grantable");
        }
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM roles WHERE business_id = $1
             AND lower(btrim(name)) = lower($2) AND id IS DISTINCT FROM $3)",
    )
    .bind(business_id)
    .bind(&name)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if taken {
        errors.add("name", "taken");
    }
    errors.finish()?;
    let saved: Uuid = sqlx::query_scalar(if id.is_some() {
        "UPDATE roles SET name = $3, description = $4, updated_at = now()
         WHERE business_id = $1 AND id = $2 RETURNING id"
    } else {
        "INSERT INTO roles (business_id, id, name, description) VALUES ($1, $2, $3, $4)
         RETURNING id"
    })
    .bind(business_id)
    .bind(id.unwrap_or_else(Uuid::new_v4))
    .bind(name)
    .bind(description)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(keys) = &permissions {
        sqlx::query("DELETE FROM role_permissions WHERE business_id = $1 AND role_id = $2")
            .bind(business_id)
            .bind(saved)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO role_permissions (business_id, role_id, permission_key)
             SELECT $1, $2, unnest($3::text[])",
        )
        .bind(business_id)
        .bind(saved)
        .bind(keys)
        .execute(&mut *tx)
        .await?;
    }
    let role = find(&mut tx, business_id, saved).await?;
    let action = if id.is_some() {
        "role.updated"
    } else {
        "role.created"
    };
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        action,
        "role",
        saved,
        json!({ "permissions": role.permissions }),
    )
    .await?;
    tx.commit().await?;
    Ok(role)
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/roles", tag = "team",
    operation_id = "createRole",
    params(("slug" = String, Path)), request_body = RoleRequest,
    responses((status = 201, body = Role), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn create(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<RoleRequest>,
) -> Result<(StatusCode, Json<Role>), ApiError> {
    Ok((
        StatusCode::CREATED,
        Json(save(&state, &staff, None, body).await?),
    ))
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/roles/{id}", tag = "team",
    operation_id = "updateRole",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = RoleRequest,
    responses((status = 200, body = Role), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<RoleRequest>,
) -> Result<Json<Role>, ApiError> {
    Ok(Json(save(&state, &staff, Some(id), body).await?))
}

/// Refused (`INVALID_TRANSITION`) while a member or a pending invitation holds it.
#[utoipa::path(delete, path = "/api/v1/b/{slug}/admin/roles/{id}", tag = "team",
    operation_id = "deleteRole",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody)))]
pub async fn delete(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::ROLES_MANAGE)?;
    staff.require_owner()?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    lock(&mut tx, business_id, id).await?;
    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM member_roles WHERE business_id = $1 AND role_id = $2)
             OR EXISTS (SELECT 1 FROM staff_invitation_roles r
                        JOIN staff_invitations i
                             ON i.business_id = r.business_id AND i.id = r.invitation_id
                        WHERE r.business_id = $1 AND r.role_id = $2 AND i.accepted_at IS NULL
                          AND i.revoked_at IS NULL AND i.expires_at > now())",
    )
    .bind(business_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if in_use {
        return Err(ApiError::InvalidTransition);
    }
    // Only spent invitations still point at it.
    sqlx::query("DELETE FROM staff_invitation_roles WHERE business_id = $1 AND role_id = $2")
        .bind(business_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM roles WHERE business_id = $1 AND id = $2")
        .bind(business_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "role.deleted",
        "role",
        id,
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
