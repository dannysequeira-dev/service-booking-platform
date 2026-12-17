//! Transactional outbox. Callers enqueue on the same transaction as the state change.

mod admin;
pub mod mail;
mod webhook;
pub mod whatsapp;
pub mod worker;

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post},
    Router,
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgConnection;
use utoipa::OpenApi;
use uuid::Uuid;

use crate::{app::AppState, config::Config, http::error::ApiError, shared::crypto};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/admin/notifications", get(admin::list))
        .route(
            "/b/{slug}/admin/notifications/{id}/retry",
            post(admin::retry),
        )
        .route(
            "/webhooks/whatsapp",
            get(webhook::verify)
                .post(webhook::receive)
                .layer(DefaultBodyLimit::max(webhook::BODY_LIMIT)),
        )
}

#[derive(OpenApi)]
#[openapi(paths(admin::list, admin::retry, webhook::verify, webhook::receive))]
pub struct Api;

pub const VERIFY_EMAIL: &str = "identity.verify_email";
pub const RESET_PASSWORD: &str = "identity.reset_password";
pub const WELCOME: &str = "identity.welcome";
pub const ACCOUNT_EXISTS: &str = "identity.account_exists";
pub const STAFF_INVITE: &str = "identity.staff_invite";
pub const APPOINTMENT_CONFIRMED: &str = "appointment.confirmed";
pub const APPOINTMENT_RESCHEDULED: &str = "appointment.rescheduled";
pub const APPOINTMENT_CANCELLED: &str = "appointment.cancelled";
pub const APPOINTMENT_REMINDER: &str = "appointment.reminder";

pub struct Email<'a> {
    pub event_type: &'a str,
    pub business_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub recipient: &'a str,
    /// Template variables. No tokens, notes, addresses or phone numbers.
    pub payload: Value,
    /// Unique per intended message; a duplicate enqueue is a no-op.
    pub dedupe_key: String,
    /// Delivery secret (e.g. a link token) and when it stops being useful.
    pub secret: Option<(&'a str, DateTime<Utc>)>,
}

pub async fn enqueue_email(
    conn: &mut PgConnection,
    config: &Config,
    email: Email<'_>,
) -> Result<(), ApiError> {
    let (ciphertext, nonce, expires_at) = match email.secret {
        Some((plain, expires_at)) => {
            let (sealed, nonce) =
                crypto::seal(&config.job_encryption_key(), &email.dedupe_key, plain)?;
            (Some(sealed), Some(nonce), Some(expires_at))
        }
        None => (None, None, None),
    };
    sqlx::query(
        "INSERT INTO notification_jobs
             (business_id, user_id, event_type, channel, recipient, payload, dedupe_key,
              secret_ciphertext, secret_nonce, secret_expires_at, max_attempts)
         VALUES ($1, $2, $3, 'email', $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (dedupe_key) DO NOTHING",
    )
    .bind(email.business_id)
    .bind(email.user_id)
    .bind(email.event_type)
    .bind(email.recipient)
    .bind(email.payload)
    .bind(&email.dedupe_key)
    .bind(ciphertext)
    .bind(nonce)
    .bind(expires_at)
    .bind(config.worker.max_attempts as i32)
    .execute(conn)
    .await?;
    Ok(())
}
