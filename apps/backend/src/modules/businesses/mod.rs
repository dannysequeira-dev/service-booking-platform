//! Server-side business resolution: request bodies never carry tenant IDs.

mod settings;

use axum::{extract::State, routing::get, Json, Router};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::ApiPath,
    },
    modules::notifications::whatsapp,
};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/public/business", get(public))
        .route(
            "/b/{slug}/admin/settings",
            get(settings::read).patch(settings::update),
        )
}

#[derive(OpenApi)]
#[openapi(paths(public, settings::read, settings::update))]
pub struct Api;

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicBusiness {
    pub name: String,
    pub locale: String,
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub currency: String,
    pub buffer_minutes: i32,
    /// `disabled` (hide the option), `simulated` (label it as a test) or `live`.
    pub whatsapp: String,
    pub policy: PublicPolicy,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicPolicy {
    pub lead_minutes: i32,
    pub horizon_days: i32,
    pub cancellation_cutoff_minutes: i32,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/public/business", tag = "public",
    params(("slug" = String, Path)),
    responses((status = 200, body = PublicBusiness), (status = 404, body = ErrorBody)))]
async fn public(
    State(state): State<AppState>,
    ApiPath(slug): ApiPath<String>,
) -> Result<Json<PublicBusiness>, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let business = by_slug(&mut conn, &slug).await?;
    let policy = policy(&mut conn, business.id).await?;
    let (contact_phone, address): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT contact_phone, contact_address FROM businesses WHERE id = $1")
            .bind(business.id)
            .fetch_one(&mut *conn)
            .await?;
    let whatsapp = whatsapp::mode(&mut conn, &state.config, business.id).await?;
    Ok(Json(PublicBusiness {
        whatsapp: whatsapp.to_owned(),
        name: business.display_name,
        locale: business.locale,
        timezone: policy.timezone.name().to_owned(),
        contact_email: business.contact_email,
        contact_phone,
        address,
        currency: policy.currency,
        buffer_minutes: BUFFER_MINUTES as i32,
        policy: PublicPolicy {
            lead_minutes: policy.lead_minutes,
            horizon_days: policy.horizon_days,
            cancellation_cutoff_minutes: policy.cancellation_cutoff_minutes,
        },
    }))
}

/// The single mandatory post-service buffer of every appointment.
pub const BUFFER_MINUTES: i64 = 30;

/// Booking rules of one business.
#[derive(Debug, Clone)]
pub struct Policy {
    pub id: Uuid,
    pub display_name: String,
    pub timezone: Tz,
    pub currency: String,
    pub lead_minutes: i32,
    pub horizon_days: i32,
    pub cancellation_cutoff_minutes: i32,
    pub slot_step_minutes: i32,
    pub reminder_offset_minutes: i32,
}

#[derive(sqlx::FromRow)]
struct PolicyRow {
    id: Uuid,
    display_name: String,
    timezone: String,
    currency: String,
    lead_minutes: i32,
    horizon_days: i32,
    cancellation_cutoff_minutes: i32,
    slot_step_minutes: i32,
    reminder_offset_minutes: i32,
}

async fn load_policy(
    conn: &mut PgConnection,
    business_id: Uuid,
    lock: &'static str,
) -> Result<Policy, ApiError> {
    let row: PolicyRow = sqlx::query_as(&format!(
        "SELECT id, display_name, timezone, currency::text AS currency, lead_minutes, horizon_days,
                cancellation_cutoff_minutes, slot_step_minutes, reminder_offset_minutes
         FROM businesses WHERE id = $1 {lock}"
    ))
    .bind(business_id)
    .fetch_one(conn)
    .await?;
    let timezone = row
        .timezone
        .parse()
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("invalid business timezone")))?;
    Ok(Policy {
        id: row.id,
        display_name: row.display_name,
        timezone,
        currency: row.currency,
        lead_minutes: row.lead_minutes,
        horizon_days: row.horizon_days,
        cancellation_cutoff_minutes: row.cancellation_cutoff_minutes,
        slot_step_minutes: row.slot_step_minutes,
        reminder_offset_minutes: row.reminder_offset_minutes,
    })
}

pub async fn policy(conn: &mut PgConnection, business_id: Uuid) -> Result<Policy, ApiError> {
    load_policy(conn, business_id, "").await
}

// Lock order for every availability-affecting write: business row, then professional
// rows sorted by ID, then the appointment row.

/// Bookings and per-professional schedule edits: concurrent with each other.
pub async fn lock_shared(conn: &mut PgConnection, business_id: Uuid) -> Result<Policy, ApiError> {
    load_policy(conn, business_id, "FOR SHARE").await
}

/// Catalog, assignment, closure and settings writes: exclude every booking.
pub async fn lock_exclusive(
    conn: &mut PgConnection,
    business_id: Uuid,
) -> Result<Policy, ApiError> {
    load_policy(conn, business_id, "FOR NO KEY UPDATE").await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Business {
    pub id: Uuid,
    pub slug: String,
    pub display_name: String,
    pub legal_name: Option<String>,
    pub contact_email: Option<String>,
    pub locale: String,
}

/// Active business by slug, otherwise `NOT_FOUND`.
pub async fn by_slug(conn: &mut PgConnection, slug: &str) -> Result<Business, ApiError> {
    sqlx::query_as(
        "SELECT id, slug, display_name, legal_name, contact_email, locale
         FROM businesses WHERE slug = $1 AND status = 'active'",
    )
    .bind(slug)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::NotFound)
}

pub fn valid_slug(slug: &str) -> bool {
    slug.len() <= 63
        && slug.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}
