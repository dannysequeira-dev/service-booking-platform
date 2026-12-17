//! Append-only audit trail: IDs and safe metadata only, never contact data or tokens.

use axum::{extract::State, routing::get, Json, Router};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::access::{perm, Staff};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::ApiQuery,
        middleware::current_request_id,
    },
    shared::pagination::{self, Page, PageQuery},
};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new().route("/b/{slug}/admin/audit", get(list))
}

#[derive(OpenApi)]
#[openapi(paths(list))]
pub struct Api;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub id: Uuid,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<Uuid>,
    pub actor_user_id: Option<Uuid>,
    pub actor_name: Option<String>,
    pub occurred_at: DateTime<Utc>,
    pub request_id: Option<Uuid>,
    /// IDs, versions and field names only.
    #[schema(value_type = Object)]
    pub metadata: Value,
}

/// Newest first.
#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/audit", tag = "audit",
    operation_id = "listAuditEvents",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<AuditEvent>), (status = 403, body = ErrorBody)))]
async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<AuditEvent>>, ApiError> {
    staff.require(perm::AUDIT_READ)?;
    let (limit, after) = query.parts()?;
    let items: Vec<AuditEvent> = sqlx::query_as(
        "SELECT e.id, e.action, e.entity_type, e.entity_id, e.actor_user_id,
                u.display_name AS actor_name, e.occurred_at, e.request_id, e.metadata
         FROM audit_events e LEFT JOIN users u ON u.id = e.actor_user_id
         WHERE e.business_id = $1 AND ($2::uuid IS NULL OR (e.occurred_at, e.id) <
               (SELECT occurred_at, id FROM audit_events WHERE business_id = $1 AND id = $2))
         ORDER BY e.occurred_at DESC, e.id DESC LIMIT $3",
    )
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |e| e.id)))
}

pub async fn record(
    conn: &mut PgConnection,
    business_id: Uuid,
    actor_user_id: Option<Uuid>,
    action: &str,
    entity_type: &str,
    entity_id: Uuid,
    metadata: Value,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO audit_events
             (business_id, actor_user_id, action, entity_type, entity_id, request_id, metadata)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(business_id)
    .bind(actor_user_id)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(current_request_id())
    .bind(metadata)
    .execute(conn)
    .await?;
    Ok(())
}
