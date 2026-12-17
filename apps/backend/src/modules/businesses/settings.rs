//! Editable business settings, guarded by an optimistic version.

use axum::{extract::State, Json};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{lock_exclusive, BUFFER_MINUTES};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::ApiJson,
    },
    modules::{
        access::{perm, Staff},
        audit, scheduling,
    },
    shared::validate::Errors,
};

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub version: i32,
    pub slug: String,
    pub display_name: String,
    pub legal_name: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    pub contact_address: Option<String>,
    pub locale: String,
    pub currency: String,
    pub timezone: String,
    pub lead_minutes: i32,
    pub horizon_days: i32,
    pub cancellation_cutoff_minutes: i32,
    pub slot_step_minutes: i32,
    pub reminder_offset_minutes: i32,
    pub reminder_enabled: bool,
    /// Business switch; nothing is sent unless the deployment also has a provider.
    pub whatsapp_enabled: bool,
    pub buffer_minutes: i32,
}

/// Absent fields are unchanged; an empty string clears an optional text.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsRequest {
    /// The version last read.
    version: i32,
    display_name: Option<String>,
    legal_name: Option<String>,
    contact_email: Option<String>,
    contact_phone: Option<String>,
    contact_address: Option<String>,
    timezone: Option<String>,
    lead_minutes: Option<i32>,
    horizon_days: Option<i32>,
    cancellation_cutoff_minutes: Option<i32>,
    slot_step_minutes: Option<i32>,
    reminder_offset_minutes: Option<i32>,
    reminder_enabled: Option<bool>,
    whatsapp_enabled: Option<bool>,
}

async fn load(conn: &mut PgConnection, business_id: Uuid) -> Result<Settings, ApiError> {
    Ok(sqlx::query_as(
        "SELECT b.version, b.slug, b.display_name, b.legal_name, b.contact_email, b.contact_phone,
                b.contact_address, b.locale, b.currency::text AS currency, b.timezone,
                b.lead_minutes, b.horizon_days, b.cancellation_cutoff_minutes, b.slot_step_minutes,
                b.reminder_offset_minutes, COALESCE(n.reminder_enabled, true) AS reminder_enabled,
                COALESCE(n.whatsapp_enabled, false) AS whatsapp_enabled,
                $2 AS buffer_minutes
         FROM businesses b LEFT JOIN notification_settings n ON n.business_id = b.id
         WHERE b.id = $1",
    )
    .bind(business_id)
    .bind(BUFFER_MINUTES as i32)
    .fetch_one(conn)
    .await?)
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/settings", tag = "settings",
    operation_id = "getSettings",
    params(("slug" = String, Path)),
    responses((status = 200, body = Settings), (status = 403, body = ErrorBody)))]
pub async fn read(State(state): State<AppState>, staff: Staff) -> Result<Json<Settings>, ApiError> {
    staff.require(perm::SETTINGS_READ)?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(load(&mut conn, staff.business.id).await?))
}

fn optional(
    errors: &mut Errors,
    field: &str,
    value: Option<String>,
    max: usize,
    slot: &mut Option<String>,
) {
    let Some(value) = value else { return };
    *slot = (!value.trim().is_empty()).then(|| errors.text(field, &value, max));
}

fn number(
    errors: &mut Errors,
    field: &str,
    value: Option<i32>,
    (min, max): (i32, i32),
    slot: &mut i32,
) {
    let Some(value) = value else { return };
    if !(min..=max).contains(&value) {
        errors.add(field, "out_of_range");
    }
    *slot = value;
}

/// A timezone change is refused while future appointments exist.
#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/settings", tag = "settings",
    operation_id = "updateSettings",
    params(("slug" = String, Path)), request_body = SettingsRequest,
    responses((status = 200, body = Settings), (status = 403, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<SettingsRequest>,
) -> Result<Json<Settings>, ApiError> {
    staff.require(perm::SETTINGS_WRITE)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    lock_exclusive(&mut tx, business_id).await?;
    let mut s = load(&mut tx, business_id).await?;
    if s.version != body.version {
        return Err(ApiError::VersionConflict);
    }
    let mut errors = Errors::default();
    if let Some(name) = &body.display_name {
        s.display_name = errors.text("displayName", name, 200);
    }
    optional(
        &mut errors,
        "legalName",
        body.legal_name,
        200,
        &mut s.legal_name,
    );
    if let Some(email) = body.contact_email {
        s.contact_email = (!email.trim().is_empty()).then(|| errors.email("contactEmail", &email));
    }
    optional(
        &mut errors,
        "contactPhone",
        body.contact_phone,
        32,
        &mut s.contact_phone,
    );
    optional(
        &mut errors,
        "contactAddress",
        body.contact_address,
        500,
        &mut s.contact_address,
    );
    let new_timezone = body.timezone.filter(|t| t != &s.timezone);
    if let Some(timezone) = &new_timezone {
        if timezone.parse::<Tz>().is_err() {
            errors.add("timezone", "invalid");
        }
    }
    let e = &mut errors;
    number(
        e,
        "leadMinutes",
        body.lead_minutes,
        (0, 43_200),
        &mut s.lead_minutes,
    );
    number(
        e,
        "horizonDays",
        body.horizon_days,
        (1, 730),
        &mut s.horizon_days,
    );
    number(
        e,
        "cancellationCutoffMinutes",
        body.cancellation_cutoff_minutes,
        (0, 43_200),
        &mut s.cancellation_cutoff_minutes,
    );
    number(
        e,
        "slotStepMinutes",
        body.slot_step_minutes,
        (5, 240),
        &mut s.slot_step_minutes,
    );
    number(
        e,
        "reminderOffsetMinutes",
        body.reminder_offset_minutes,
        (1, 43_200),
        &mut s.reminder_offset_minutes,
    );
    errors.finish()?;
    if let Some(timezone) = new_timezone {
        let upcoming: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM appointments WHERE business_id = $1 AND status = 'confirmed'
                 AND blocked_end_at > now() ORDER BY start_at, id",
        )
        .bind(business_id)
        .fetch_all(&mut *tx)
        .await?;
        if !upcoming.is_empty() {
            return Err(scheduling::conflict(&staff, None, upcoming));
        }
        s.timezone = timezone;
    }
    sqlx::query(
        "UPDATE businesses SET display_name = $2, legal_name = $3, contact_email = $4,
             contact_phone = $5, contact_address = $6, timezone = $7, lead_minutes = $8,
             horizon_days = $9, cancellation_cutoff_minutes = $10, slot_step_minutes = $11,
             reminder_offset_minutes = $12, version = version + 1, updated_at = now()
         WHERE id = $1",
    )
    .bind(business_id)
    .bind(&s.display_name)
    .bind(&s.legal_name)
    .bind(&s.contact_email)
    .bind(&s.contact_phone)
    .bind(&s.contact_address)
    .bind(&s.timezone)
    .bind(s.lead_minutes)
    .bind(s.horizon_days)
    .bind(s.cancellation_cutoff_minutes)
    .bind(s.slot_step_minutes)
    .bind(s.reminder_offset_minutes)
    .execute(&mut *tx)
    .await?;
    if let Some(enabled) = body.reminder_enabled {
        sqlx::query(
            "INSERT INTO notification_settings (business_id, reminder_enabled) VALUES ($1, $2)
             ON CONFLICT (business_id) DO UPDATE SET reminder_enabled = $2, updated_at = now()",
        )
        .bind(business_id)
        .bind(enabled)
        .execute(&mut *tx)
        .await?;
        if !enabled {
            sqlx::query(
                "UPDATE notification_jobs SET state = 'cancelled',
                        last_error_code = 'reminders_disabled', updated_at = now()
                 WHERE business_id = $1 AND event_type = 'appointment.reminder'
                   AND state = 'queued'",
            )
            .bind(business_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    if let Some(enabled) = body.whatsapp_enabled {
        sqlx::query(
            "INSERT INTO notification_settings (business_id, whatsapp_enabled) VALUES ($1, $2)
             ON CONFLICT (business_id) DO UPDATE SET whatsapp_enabled = $2, updated_at = now()",
        )
        .bind(business_id)
        .bind(enabled)
        .execute(&mut *tx)
        .await?;
        if !enabled {
            sqlx::query(
                "UPDATE notification_jobs SET state = 'cancelled',
                        last_error_code = 'business_disabled', updated_at = now()
                 WHERE business_id = $1 AND channel = 'whatsapp' AND state = 'queued'",
            )
            .bind(business_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "settings.updated",
        "business",
        business_id,
        json!({}),
    )
    .await?;
    let saved = load(&mut tx, business_id).await?;
    tx.commit().await?;
    Ok(Json(saved))
}
