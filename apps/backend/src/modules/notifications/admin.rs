//! Delivery status for staff (no recipients, payloads or secrets) and manual retry.

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiPath, ApiQuery},
    },
    modules::{
        access::{perm, Staff},
        audit,
    },
    shared::pagination::{self, Page, PageQuery},
};

/// A definite failure of a message that can still be rebuilt: identity mail loses its
/// one-time secret when it fails, so it is re-requested instead.
const RETRYABLE: &str =
    "state = 'failed' AND event_type LIKE 'appointment.%' AND recipient IS NOT NULL";

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct NotificationJob {
    pub id: Uuid,
    pub channel: String,
    pub event_type: String,
    /// `queued`, `processing`, `sent`, `delivered`, `failed`, `unknown`, `skipped`
    /// or `cancelled`.
    pub status: String,
    pub attempts: i32,
    pub max_attempts: i32,
    pub error_code: Option<String>,
    pub appointment_id: Option<Uuid>,
    pub client_id: Option<Uuid>,
    pub scheduled_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub retryable: bool,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct JobQuery {
    status: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
}

/// Newest first.
#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/notifications", tag = "notifications",
    operation_id = "listNotifications",
    params(("slug" = String, Path), JobQuery),
    responses((status = 200, body = Page<NotificationJob>), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<JobQuery>,
) -> Result<Json<Page<NotificationJob>>, ApiError> {
    staff.require(perm::NOTIFICATIONS_READ)?;
    let (limit, after) = PageQuery {
        limit: query.limit,
        cursor: query.cursor,
    }
    .parts()?;
    let items: Vec<NotificationJob> = sqlx::query_as(&format!(
        "SELECT id, channel, event_type, state AS status, attempts, max_attempts,
                last_error_code AS error_code, appointment_id, client_id, scheduled_at,
                created_at, ({RETRYABLE}) AS retryable
         FROM notification_jobs
         WHERE business_id = $1 AND ($2::text IS NULL OR state = $2)
           AND ($3::uuid IS NULL OR (created_at, id) <
               (SELECT created_at, id FROM notification_jobs WHERE business_id = $1 AND id = $3))
         ORDER BY created_at DESC, id DESC LIMIT $4"
    ))
    .bind(staff.business.id)
    .bind(query.status)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |j| j.id)))
}

/// `unknown` outcomes are never replayed: they may already have been delivered.
#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/notifications/{id}/retry",
    tag = "notifications", operation_id = "retryNotification",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 202), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody)))]
pub async fn retry(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::NOTIFICATIONS_RETRY)?;
    let mut tx = state.pool.begin().await?;
    let retryable: bool = sqlx::query_scalar(&format!(
        "SELECT ({RETRYABLE}) FROM notification_jobs WHERE business_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(staff.business.id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if !retryable {
        return Err(ApiError::InvalidTransition);
    }
    // Attempt numbers stay unique, so the budget grows instead of the counter resetting.
    sqlx::query(
        "UPDATE notification_jobs SET state = 'queued', available_at = now(),
                max_attempts = attempts + $3, last_error_code = NULL,
                provider_message_id = NULL, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(state.config.worker.max_attempts as i32)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "notification.retried",
        "notification",
        id,
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::ACCEPTED)
}
