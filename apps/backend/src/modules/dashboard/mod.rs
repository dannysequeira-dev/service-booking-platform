//! Aggregates limited to what the member may already list; other blocks are omitted.

use axum::{extract::State, routing::get, Json, Router};
use chrono::{Days, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use super::{
    access::{perm, Staff},
    businesses,
    scheduling::engine,
};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::ApiQuery,
    },
};

const MAX_RANGE_DAYS: i64 = 92;

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new().route("/b/{slug}/admin/dashboard", get(dashboard))
}

#[derive(OpenApi)]
#[openapi(paths(dashboard))]
pub struct Api;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RangeQuery {
    /// Local date, default today.
    from: Option<NaiveDate>,
    /// Local date, inclusive, default six days after `from`.
    to: Option<NaiveDate>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentTotals {
    pub confirmed: i64,
    pub completed: i64,
    pub cancelled: i64,
    pub no_show: i64,
    /// Confirmed and not yet started.
    pub upcoming: i64,
    /// Service minutes of every non-cancelled appointment.
    pub booked_minutes: i64,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appointments: Option<AppointmentTotals>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_clients: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_clients: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_notifications: Option<i64>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/dashboard", tag = "dashboard",
    operation_id = "getDashboard",
    params(("slug" = String, Path), RangeQuery),
    responses((status = 200, body = Dashboard), (status = 404, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn dashboard(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<RangeQuery>,
) -> Result<Json<Dashboard>, ApiError> {
    let business_id = staff.business.id;
    let mut conn = state.pool.acquire().await?;
    let policy = businesses::policy(&mut conn, business_id).await?;
    let from = query
        .from
        .unwrap_or_else(|| Utc::now().with_timezone(&policy.timezone).date_naive());
    let to = query
        .to
        .or_else(|| from.checked_add_days(Days::new(6)))
        .ok_or_else(|| ApiError::field("to", "out_of_range"))?;
    if !(0..MAX_RANGE_DAYS).contains(&(to - from).num_days()) {
        return Err(ApiError::field("to", "out_of_range"));
    }
    let start = engine::window(policy.timezone, from, 0, 24 * 60)
        .ok_or_else(|| ApiError::field("from", "invalid"))?
        .from;
    let end = engine::window(policy.timezone, to, 0, 24 * 60)
        .ok_or_else(|| ApiError::field("to", "invalid"))?
        .to;

    let all = staff.has(perm::APPOINTMENTS_READ_ALL);
    let appointments = if all || staff.has(perm::APPOINTMENTS_READ_OWN) {
        let only = (!all).then(|| staff.professional_id.unwrap_or(Uuid::nil()));
        Some(
            sqlx::query_as(
                "SELECT count(*) FILTER (WHERE status = 'confirmed') AS confirmed,
                        count(*) FILTER (WHERE status = 'completed') AS completed,
                        count(*) FILTER (WHERE status = 'cancelled') AS cancelled,
                        count(*) FILTER (WHERE status = 'no_show') AS no_show,
                        count(*) FILTER (WHERE status = 'confirmed' AND start_at > now())
                            AS upcoming,
                        COALESCE(sum(total_service_minutes) FILTER (WHERE status <> 'cancelled'),
                                 0)::bigint AS booked_minutes
                 FROM appointments
                 WHERE business_id = $1 AND start_at >= $2 AND start_at < $3
                   AND ($4::uuid IS NULL OR professional_id = $4)",
            )
            .bind(business_id)
            .bind(start)
            .bind(end)
            .bind(only)
            .fetch_one(&mut *conn)
            .await?,
        )
    } else {
        None
    };
    let (active_clients, new_clients) = if staff.has(perm::CLIENTS_READ_ALL) {
        let (active, new): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE status = 'active'),
                    count(*) FILTER (WHERE created_at >= $2 AND created_at < $3)
             FROM clients WHERE business_id = $1",
        )
        .bind(business_id)
        .bind(start)
        .bind(end)
        .fetch_one(&mut *conn)
        .await?;
        (Some(active), Some(new))
    } else {
        (None, None)
    };
    let failed_notifications = if staff.has(perm::NOTIFICATIONS_READ) {
        Some(
            sqlx::query_scalar(
                "SELECT count(*) FROM notification_jobs
                 WHERE business_id = $1 AND state IN ('failed', 'unknown')",
            )
            .bind(business_id)
            .fetch_one(&mut *conn)
            .await?,
        )
    } else {
        None
    };
    Ok(Json(Dashboard {
        from,
        to,
        timezone: policy.timezone.name().to_owned(),
        appointments,
        active_clients,
        new_clients,
        failed_notifications,
    }))
}
