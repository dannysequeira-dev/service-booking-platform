//! Append-only audit trail: IDs and safe metadata only, never contact data or tokens.

use axum::Router;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{app::AppState, http::middleware::current_request_id};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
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
