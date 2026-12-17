//! Customer self-service profile and WhatsApp preference.

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgConnection;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

pub mod admin;

use super::{access::Customer, audit, legal};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::ApiJson,
    },
    shared::validate::{Address, Errors},
};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/me/profile", get(read).patch(update))
        .route("/b/{slug}/me/preferences/whatsapp", put(preference))
        .merge(admin::routes())
}

#[derive(OpenApi)]
#[openapi(paths(read, update, preference))]
pub struct Api;

/// Validated customer contact data.
pub struct Profile {
    pub given_names: String,
    pub family_names: String,
    pub phone: String,
    pub address: Address,
}

impl Profile {
    pub fn validate(
        errors: &mut Errors,
        given_names: &str,
        family_names: &str,
        phone: &str,
        address: &Address,
    ) -> Self {
        Self {
            given_names: errors.text("givenNames", given_names, 120),
            family_names: errors.text("familyNames", family_names, 120),
            phone: errors.phone("whatsappPhone", phone),
            address: errors.address(address),
        }
    }

    pub fn display_name(&self) -> String {
        format!("{} {}", self.given_names, self.family_names)
    }
}

/// Creates or completes the client linked to this account. Never matches offline
/// records by email or phone.
pub async fn upsert_linked(
    conn: &mut PgConnection,
    business_id: Uuid,
    user_id: Uuid,
    email: &str,
    profile: &Profile,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO clients
             (business_id, linked_user_id, given_names, family_names, email, normalized_email,
              whatsapp_phone_e164, address_country_code, address_line, address_province,
              address_locality, address_district, origin, profile_completed_at)
         VALUES ($1, $2, $3, $4, $5, lower($5), $6, $7, $8, $9, $10, $11, 'self_service', now())
         ON CONFLICT (business_id, linked_user_id) WHERE linked_user_id IS NOT NULL
         DO UPDATE SET given_names = $3, family_names = $4, email = $5, normalized_email = lower($5),
              whatsapp_phone_e164 = $6, address_country_code = $7, address_line = $8,
              address_province = $9, address_locality = $10, address_district = $11,
              profile_completed_at = now(), updated_at = now()
         RETURNING id",
    )
    .bind(business_id)
    .bind(user_id)
    .bind(&profile.given_names)
    .bind(&profile.family_names)
    .bind(email)
    .bind(&profile.phone)
    .bind(&profile.address.country_code)
    .bind(&profile.address.line)
    .bind(&profile.address.province)
    .bind(&profile.address.locality)
    .bind(&profile.address.district)
    .fetch_one(conn)
    .await
}

/// Records a grant (`Some((notice, phone))`) or a revocation and updates the preference.
/// A grant is not verification: nothing may be sent until the number is verified.
pub async fn set_whatsapp(
    conn: &mut PgConnection,
    business_id: Uuid,
    client_id: Uuid,
    user_id: Uuid,
    grant: Option<(Uuid, &str)>,
    source: &str,
) -> sqlx::Result<()> {
    let consent = Consent {
        business_id,
        client_id,
        user_id: Some(user_id),
        actor_user_id: Some(user_id),
        source,
        evidence: json!({}),
    };
    record_consent(conn, consent, grant).await
}

/// Opt-out received from the number itself.
pub async fn opt_out_phone(conn: &mut PgConnection, phone: &str) -> sqlx::Result<()> {
    let clients: Vec<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT c.business_id, c.id, c.linked_user_id FROM clients c
         JOIN client_contact_preferences p ON p.business_id = c.business_id AND p.client_id = c.id
         WHERE c.whatsapp_phone_e164 = $1 AND p.whatsapp_enabled FOR UPDATE OF c",
    )
    .bind(phone)
    .fetch_all(&mut *conn)
    .await?;
    for (business_id, client_id, user_id) in clients {
        cancel_queued_whatsapp(conn, business_id, client_id, "consent_revoked").await?;
        let consent = Consent {
            business_id,
            client_id,
            user_id,
            actor_user_id: None,
            source: "whatsapp_opt_out",
            evidence: json!({}),
        };
        record_consent(conn, consent, None).await?;
    }
    Ok(())
}

struct Consent<'a> {
    business_id: Uuid,
    client_id: Uuid,
    /// The account of the person, absent for offline records.
    user_id: Option<Uuid>,
    /// Absent when the number itself opted out.
    actor_user_id: Option<Uuid>,
    source: &'a str,
    evidence: Value,
}

async fn record_consent(
    conn: &mut PgConnection,
    consent: Consent<'_>,
    grant: Option<(Uuid, &str)>,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO consent_events
             (business_id, client_id, user_id, purpose, granted, document_id, phone_e164,
              source, actor_user_id, evidence)
         VALUES ($1, $2, $3, 'whatsapp_transactional', $4, $5, $6, $7, $8, $9)",
    )
    .bind(consent.business_id)
    .bind(consent.client_id)
    .bind(consent.user_id)
    .bind(grant.is_some())
    .bind(grant.map(|g| g.0))
    .bind(grant.map(|g| g.1))
    .bind(consent.source)
    .bind(consent.actor_user_id)
    .bind(consent.evidence)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO client_contact_preferences (business_id, client_id, whatsapp_enabled)
         VALUES ($1, $2, $3)
         ON CONFLICT (business_id, client_id)
         DO UPDATE SET whatsapp_enabled = $3, revised_at = now()",
    )
    .bind(consent.business_id)
    .bind(consent.client_id)
    .bind(grant.is_some())
    .execute(conn)
    .await?;
    Ok(())
}

/// The destination or its owner changed: consent (with a revocation event if there
/// was one), verification and queued sends are all dropped.
pub async fn reset_whatsapp(
    conn: &mut PgConnection,
    business_id: Uuid,
    client_id: Uuid,
    user_id: Option<Uuid>,
    actor_user_id: Uuid,
    reason: &str,
) -> sqlx::Result<()> {
    let had_consent: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT whatsapp_enabled FROM client_contact_preferences
                          WHERE business_id = $1 AND client_id = $2), false)",
    )
    .bind(business_id)
    .bind(client_id)
    .fetch_one(&mut *conn)
    .await?;
    if had_consent {
        let consent = Consent {
            business_id,
            client_id,
            user_id,
            actor_user_id: Some(actor_user_id),
            source: reason,
            evidence: json!({}),
        };
        record_consent(conn, consent, None).await?;
    }
    sqlx::query(
        "UPDATE client_contact_preferences SET verification_state = 'unverified',
                verified_phone_e164 = NULL, verified_at = NULL
         WHERE business_id = $1 AND client_id = $2",
    )
    .bind(business_id)
    .bind(client_id)
    .execute(&mut *conn)
    .await?;
    cancel_queued_whatsapp(conn, business_id, client_id, reason).await
}

async fn cancel_queued_whatsapp(
    conn: &mut PgConnection,
    business_id: Uuid,
    client_id: Uuid,
    reason: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE notification_jobs SET state = 'cancelled', last_error_code = $3, updated_at = now()
         WHERE business_id = $1 AND client_id = $2 AND channel = 'whatsapp' AND state = 'queued'",
    )
    .bind(business_id)
    .bind(client_id)
    .bind(reason)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProfileResponse {
    pub given_names: String,
    pub family_names: String,
    pub email: String,
    pub email_verified: bool,
    pub whatsapp_phone: String,
    pub address: Address,
    pub status: String,
    pub profile_complete: bool,
    pub whatsapp_consent: bool,
    /// `unverified`, `pending` or `verified`; sends require `verified`.
    pub whatsapp_verification: String,
    /// False when the latest terms or privacy version is not accepted yet.
    pub legal_current: bool,
}

#[derive(sqlx::FromRow)]
struct ProfileRow {
    given_names: Option<String>,
    family_names: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    country_code: Option<String>,
    line: Option<String>,
    province: Option<String>,
    locality: Option<String>,
    district: Option<String>,
    status: String,
    complete: bool,
    whatsapp_consent: bool,
    verification: String,
}

async fn fetch(state: &AppState, customer: &Customer) -> Result<ProfileResponse, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let row: ProfileRow = sqlx::query_as(
        "SELECT c.given_names, c.family_names, c.email, c.whatsapp_phone_e164 AS phone,
                c.address_country_code AS country_code, c.address_line AS line,
                c.address_province AS province, c.address_locality AS locality,
                c.address_district AS district, c.status,
                c.profile_completed_at IS NOT NULL AS complete,
                COALESCE(p.whatsapp_enabled, false) AS whatsapp_consent,
                COALESCE(p.verification_state, 'unverified') AS verification
         FROM clients c LEFT JOIN client_contact_preferences p
              ON p.business_id = c.business_id AND p.client_id = c.id
         WHERE c.business_id = $1 AND c.id = $2",
    )
    .bind(customer.business.id)
    .bind(customer.client_id)
    .fetch_one(&mut *conn)
    .await?;
    let legal_current = match legal::require_current_acceptance(
        &mut conn,
        state.config.app_env,
        &customer.business,
        customer.session.user_id,
    )
    .await
    {
        Ok(()) => true,
        Err(ApiError::LegalRequired) => false,
        Err(other) => return Err(other),
    };
    Ok(ProfileResponse {
        given_names: row.given_names.unwrap_or_default(),
        family_names: row.family_names.unwrap_or_default(),
        email: row.email.unwrap_or_default(),
        email_verified: customer.session.email_verified,
        whatsapp_phone: row.phone.unwrap_or_default(),
        address: Address {
            country_code: row.country_code.unwrap_or_default(),
            line: row.line.unwrap_or_default(),
            province: row.province,
            locality: row.locality,
            district: row.district,
        },
        status: row.status,
        profile_complete: row.complete,
        whatsapp_consent: row.whatsapp_consent,
        whatsapp_verification: row.verification,
        legal_current,
    })
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/me/profile", tag = "customer",
    params(("slug" = String, Path)),
    responses((status = 200, body = ProfileResponse), (status = 401, body = ErrorBody),
              (status = 403, body = ErrorBody)))]
async fn read(
    State(state): State<AppState>,
    customer: Customer,
) -> Result<Json<ProfileResponse>, ApiError> {
    Ok(Json(fetch(&state, &customer).await?))
}

/// Email is not editable here.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileUpdate {
    given_names: String,
    family_names: String,
    whatsapp_phone: String,
    address: Address,
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/me/profile", tag = "customer",
    params(("slug" = String, Path)), request_body = ProfileUpdate,
    responses((status = 200, body = ProfileResponse), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn update(
    State(state): State<AppState>,
    customer: Customer,
    ApiJson(body): ApiJson<ProfileUpdate>,
) -> Result<Json<ProfileResponse>, ApiError> {
    let mut errors = Errors::default();
    let profile = Profile::validate(
        &mut errors,
        &body.given_names,
        &body.family_names,
        &body.whatsapp_phone,
        &body.address,
    );
    errors.finish()?;
    let business_id = customer.business.id;
    let client_id = customer.client_id;
    let user_id = customer.session.user_id;
    let mut tx = state.pool.begin().await?;
    let (old_phone, email): (Option<String>, String) = sqlx::query_as(
        "SELECT c.whatsapp_phone_e164, u.email FROM clients c JOIN users u ON u.id = c.linked_user_id
         WHERE c.business_id = $1 AND c.id = $2 FOR UPDATE OF c",
    )
    .bind(business_id)
    .bind(client_id)
    .fetch_one(&mut *tx)
    .await?;
    upsert_linked(&mut tx, business_id, user_id, &email, &profile).await?;
    sqlx::query("UPDATE users SET display_name = $2, updated_at = now() WHERE id = $1")
        .bind(user_id)
        .bind(profile.display_name())
        .execute(&mut *tx)
        .await?;
    if old_phone.as_deref() != Some(profile.phone.as_str()) {
        // A new number never inherits consent or verification.
        reset_whatsapp(
            &mut tx,
            business_id,
            client_id,
            Some(user_id),
            user_id,
            "phone_changed",
        )
        .await?;
    }
    audit::record(
        &mut tx,
        business_id,
        Some(user_id),
        "client.profile_updated",
        "client",
        client_id,
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(fetch(&state, &customer).await?))
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/me/preferences/whatsapp", tag = "customer",
    params(("slug" = String, Path)), request_body = legal::WhatsappChoice,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn preference(
    State(state): State<AppState>,
    customer: Customer,
    ApiJson(choice): ApiJson<legal::WhatsappChoice>,
) -> Result<StatusCode, ApiError> {
    let business_id = customer.business.id;
    let client_id = customer.client_id;
    let mut tx = state.pool.begin().await?;
    let phone: Option<String> = sqlx::query_scalar(
        "SELECT whatsapp_phone_e164 FROM clients WHERE business_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(business_id)
    .bind(client_id)
    .fetch_one(&mut *tx)
    .await?;
    // Revocation is never blocked by document versions.
    let grant = if choice.granted {
        let documents = legal::current_documents(
            &mut tx,
            state.config.app_env,
            &customer.business,
            &customer.business.locale,
        )
        .await?;
        let notice = documents
            .iter()
            .find(|d| d.kind == "whatsapp_notice" && Some(d.id) == choice.notice_document_id)
            .ok_or_else(|| ApiError::field("noticeDocumentId", "stale"))?;
        let phone = phone
            .as_deref()
            .ok_or_else(|| ApiError::field("whatsappPhone", "required"))?;
        Some((notice.id, phone))
    } else {
        cancel_queued_whatsapp(&mut tx, business_id, client_id, "consent_revoked").await?;
        None
    };
    set_whatsapp(
        &mut tx,
        business_id,
        client_id,
        customer.session.user_id,
        grant,
        "account",
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
