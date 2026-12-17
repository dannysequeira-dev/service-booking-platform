//! Privacy requests: customer intake, owner queue with due date and identity check,
//! subject data export and anonymization. Everything is scoped to one business.

use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use chrono::{DateTime, Datelike, Days, NaiveTime, Utc, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgConnection;
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use super::{
    access::{perm, Customer, Staff},
    audit, businesses, scheduling,
};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    shared::{
        pagination::{self, Page, PageQuery},
        rate_limit,
        validate::Errors,
    },
};

/// Resolution period of Law 8968 art. 7. Holidays are not known: the owner adjusts.
const BUSINESS_DAYS: u32 = 5;
/// No extension may move the due date further than this from reception.
const MAX_DUE_DAYS: i64 = 30;
const COLUMNS: &str = "r.id, r.request_type, r.status, r.details, r.received_at, r.due_at, \
    r.resolved_at, r.client_id, c.display_name AS client_name, \
    r.outcome->'identity'->>'method' AS identity_method, r.outcome->>'note' AS note";
const FROM: &str = "privacy_requests r LEFT JOIN clients c \
    ON c.business_id = r.business_id AND c.id = r.client_id";

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/me/privacy-requests", get(mine).post(create))
        .route("/b/{slug}/admin/privacy-requests", get(queue))
        .route("/b/{slug}/admin/privacy-requests/{id}", patch(review))
        .route("/b/{slug}/admin/privacy-requests/{id}/export", get(export))
        .route(
            "/b/{slug}/admin/privacy-requests/{id}/anonymize",
            post(anonymize),
        )
}

#[derive(OpenApi)]
#[openapi(paths(create, mine, queue, review, export, anonymize))]
pub struct Api;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyRequest {
    pub id: Uuid,
    /// `access`, `correction`, `deletion` or `withdrawal`.
    #[serde(rename = "type")]
    pub request_type: String,
    /// `received`, `in_review`, `fulfilled` or `rejected`.
    pub status: String,
    pub details: Option<String>,
    pub received_at: DateTime<Utc>,
    pub due_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub client_id: Option<Uuid>,
    pub client_name: Option<String>,
    /// Set once the owner recorded the identity check.
    pub identity_method: Option<String>,
    pub note: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPrivacyRequest {
    #[serde(rename = "type")]
    request_type: String,
    details: Option<String>,
}

fn due_date(received: DateTime<Utc>, zone: Tz) -> DateTime<Utc> {
    let mut date = received.with_timezone(&zone).date_naive();
    let mut left = BUSINESS_DAYS;
    while left > 0 {
        date = date.checked_add_days(Days::new(1)).unwrap_or(date);
        if !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
            left -= 1;
        }
    }
    let end = NaiveTime::from_hms_opt(23, 59, 0).unwrap_or_default();
    date.and_time(end)
        .and_local_timezone(zone)
        .earliest()
        .map_or_else(|| received + chrono::Duration::days(7), |t| t.to_utc())
}

async fn load(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
) -> Result<PrivacyRequest, ApiError> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE r.business_id = $1 AND r.id = $2"
    ))
    .bind(business_id)
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::NotFound)
}

/// Available whatever legal version is pending.
#[utoipa::path(post, path = "/api/v1/b/{slug}/me/privacy-requests", tag = "privacy",
    operation_id = "createPrivacyRequest", params(("slug" = String, Path)),
    request_body = NewPrivacyRequest,
    responses((status = 201, body = PrivacyRequest), (status = 422, body = ErrorBody),
              (status = 429, body = ErrorBody)))]
async fn create(
    State(state): State<AppState>,
    customer: Customer,
    ApiJson(body): ApiJson<NewPrivacyRequest>,
) -> Result<(StatusCode, Json<PrivacyRequest>), ApiError> {
    let subject = customer.session.user_id.to_string();
    rate_limit::check(&state, "privacy.request", &subject, 10, 3600).await?;
    let mut errors = Errors::default();
    if !["access", "correction", "deletion", "withdrawal"].contains(&body.request_type.as_str()) {
        errors.add("type", "invalid");
    }
    let details = body
        .details
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    if details.is_some_and(|d| d.chars().count() > 2000) {
        errors.add("details", "too_long");
    }
    errors.finish()?;
    let business_id = customer.business.id;
    let mut tx = state.pool.begin().await?;
    let policy = businesses::policy(&mut tx, business_id).await?;
    let now = Utc::now();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO privacy_requests (business_id, requester_user_id, client_id, request_type,
             details, received_at, due_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(business_id)
    .bind(customer.session.user_id)
    .bind(customer.client_id)
    .bind(&body.request_type)
    .bind(details)
    .bind(now)
    .bind(due_date(now, policy.timezone))
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        business_id,
        Some(customer.session.user_id),
        "privacy.requested",
        "privacy_request",
        id,
        json!({ "type": body.request_type }),
    )
    .await?;
    let request = load(&mut tx, business_id, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(request)))
}

/// Own requests, newest first.
#[utoipa::path(get, path = "/api/v1/b/{slug}/me/privacy-requests", tag = "privacy",
    operation_id = "listMyPrivacyRequests", params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<PrivacyRequest>)))]
async fn mine(
    State(state): State<AppState>,
    customer: Customer,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<PrivacyRequest>>, ApiError> {
    let (limit, after) = query.parts()?;
    let items: Vec<PrivacyRequest> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM {FROM}
         WHERE r.business_id = $1 AND r.requester_user_id = $2
           AND ($3::uuid IS NULL OR (r.received_at, r.id) <
               (SELECT received_at, id FROM privacy_requests WHERE business_id = $1 AND id = $3))
         ORDER BY r.received_at DESC, r.id DESC LIMIT $4"
    ))
    .bind(customer.business.id)
    .bind(customer.session.user_id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |r| r.id)))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct QueueQuery {
    status: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
}

/// Earliest due first.
#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/privacy-requests", tag = "privacy",
    operation_id = "listPrivacyRequests", params(("slug" = String, Path), QueueQuery),
    responses((status = 200, body = Page<PrivacyRequest>), (status = 403, body = ErrorBody)))]
async fn queue(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<QueueQuery>,
) -> Result<Json<Page<PrivacyRequest>>, ApiError> {
    staff.require(perm::PRIVACY_MANAGE)?;
    let (limit, after) = PageQuery {
        limit: query.limit,
        cursor: query.cursor,
    }
    .parts()?;
    let items: Vec<PrivacyRequest> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM {FROM}
         WHERE r.business_id = $1 AND ($2::text IS NULL OR r.status = $2)
           AND ($3::uuid IS NULL OR (r.due_at, r.id) >
               (SELECT due_at, id FROM privacy_requests WHERE business_id = $1 AND id = $3))
         ORDER BY r.due_at, r.id LIMIT $4"
    ))
    .bind(staff.business.id)
    .bind(query.status)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |r| r.id)))
}

#[derive(Deserialize, Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum IdentityMethod {
    /// The request came from the verified account and was confirmed there.
    VerifiedAccount,
    InPerson,
    PhoneCall,
    WrittenForm,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivacyReview {
    /// `in_review`, `fulfilled` or `rejected`.
    status: Option<String>,
    /// Extension only: later than the current due date and at most 30 days after
    /// reception. Needs `dueReason`.
    due_at: Option<DateTime<Utc>>,
    /// Why the due date moves. Recorded in the audit trail: no personal data.
    due_reason: Option<String>,
    identity_method: Option<IdentityMethod>,
    /// Outcome shown to the requester; required to reject.
    note: Option<String>,
}

/// Locks an open request.
async fn open(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
) -> Result<PrivacyRequest, ApiError> {
    sqlx::query("SELECT 1 FROM privacy_requests WHERE business_id = $1 AND id = $2 FOR UPDATE")
        .bind(business_id)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    let request = load(conn, business_id, id).await?;
    if matches!(request.status.as_str(), "fulfilled" | "rejected") {
        return Err(ApiError::InvalidTransition);
    }
    Ok(request)
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/privacy-requests/{id}", tag = "privacy",
    operation_id = "reviewPrivacyRequest",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = PrivacyReview,
    responses((status = 200, body = PrivacyRequest), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn review(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<PrivacyReview>,
) -> Result<Json<PrivacyRequest>, ApiError> {
    staff.require(perm::PRIVACY_MANAGE)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    let request = open(&mut tx, business_id, id).await?;
    let status = body.status.unwrap_or_else(|| request.status.clone());
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let allowed = status == request.status
        || matches!(
            (request.status.as_str(), status.as_str()),
            ("received", "in_review" | "rejected") | ("in_review", "fulfilled" | "rejected")
        );
    if !allowed {
        return Err(ApiError::InvalidTransition);
    }
    let mut errors = Errors::default();
    if status == "fulfilled" && body.identity_method.is_none() && request.identity_method.is_none()
    {
        errors.add("identityMethod", "required");
    }
    if status == "rejected" && note.is_none() {
        errors.add("note", "required");
    }
    if note.is_some_and(|n| n.chars().count() > 1000) {
        errors.add("note", "too_long");
    }
    let due_reason = body
        .due_reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if let Some(due) = body.due_at {
        let limit = request.received_at + chrono::Duration::days(MAX_DUE_DAYS);
        if due <= request.due_at || due > limit {
            errors.add("dueAt", "out_of_range");
        }
        if due_reason.is_none() {
            errors.add("dueReason", "required");
        }
    }
    if due_reason.is_some_and(|r| r.chars().count() > 500) {
        errors.add("dueReason", "too_long");
    }
    errors.finish()?;
    let extension = body
        .due_at
        .map(|due| json!({ "from": request.due_at, "to": due, "reason": due_reason }));
    let mut outcome = serde_json::Map::new();
    if let Some(method) = body.identity_method {
        let check = json!({ "method": method, "at": Utc::now() });
        outcome.insert("identity".into(), check);
    }
    if let Some(note) = note {
        outcome.insert("note".into(), json!(note));
    }
    sqlx::query(
        "UPDATE privacy_requests SET status = $3, due_at = COALESCE($4, due_at),
                outcome = outcome || $5,
                resolved_at = CASE WHEN $3 IN ('fulfilled', 'rejected') THEN now() END,
                assigned_membership_id = $6, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(id)
    .bind(&status)
    .bind(body.due_at)
    .bind(Value::Object(outcome))
    .bind(staff.membership_id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "privacy.reviewed",
        "privacy_request",
        id,
        json!({ "status": status, "dueExtension": extension }),
    )
    .await?;
    let request = load(&mut tx, business_id, id).await?;
    tx.commit().await?;
    Ok(Json(request))
}

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ExportQuery {
    /// Staff notes are left out unless the owner reviewed them for third-party data.
    #[serde(default)]
    include_notes: bool,
}

/// One statement per section; `$1` business, `$2` client.
const SECTIONS: [(&str, &str); 6] = [
    (
        "profile",
        "SELECT to_jsonb(x) FROM (SELECT given_names, family_names, email,
             whatsapp_phone_e164, address_country_code, address_line, address_province,
             address_locality, address_district, status, created_at
         FROM clients WHERE business_id = $1 AND id = $2) x",
    ),
    (
        "account",
        "SELECT to_jsonb(x) FROM (SELECT u.email, u.display_name, u.email_verified_at,
             u.created_at, ARRAY(SELECT provider FROM external_identities e
                                 WHERE e.user_id = u.id) AS linked_providers
         FROM clients c JOIN users u ON u.id = c.linked_user_id
         WHERE c.business_id = $1 AND c.id = $2) x",
    ),
    (
        "appointments",
        "SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT a.id, a.status, a.start_at, a.end_at,
             a.timezone, a.professional_name, a.total_service_minutes,
             a.customer_visible_reason, a.created_at,
             ARRAY(SELECT service_name_snapshot FROM appointment_items i
                   WHERE i.business_id = a.business_id AND i.appointment_id = a.id
                   ORDER BY position) AS services
         FROM appointments a WHERE a.business_id = $1 AND a.client_id = $2
         ORDER BY a.start_at) x",
    ),
    (
        "consents",
        "SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT purpose, granted, phone_e164, captured_at,
             source FROM consent_events WHERE business_id = $1 AND client_id = $2
         ORDER BY captured_at) x",
    ),
    (
        "legalAcceptances",
        "SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT d.kind, d.locale, d.version, l.action,
             l.accepted_at
         FROM clients c JOIN legal_acceptances l
              ON l.business_id = c.business_id AND l.user_id = c.linked_user_id
         JOIN legal_documents d ON d.business_id = l.business_id AND d.id = l.document_id
         WHERE c.business_id = $1 AND c.id = $2 ORDER BY l.accepted_at) x",
    ),
    (
        "notifications",
        "SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT channel, event_type, state, created_at
         FROM notification_jobs WHERE business_id = $1 AND client_id = $2
         ORDER BY created_at) x",
    ),
];

const NOTES: &str = "SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT body, created_at, updated_at
    FROM client_notes WHERE business_id = $1 AND client_id = $2 AND deleted_at IS NULL
    ORDER BY created_at) x";

/// The client a verified request is about.
fn subject(request: &PrivacyRequest) -> Result<Uuid, ApiError> {
    if request.identity_method.is_none() || request.status == "rejected" {
        return Err(ApiError::InvalidTransition);
    }
    request.client_id.ok_or(ApiError::InvalidTransition)
}

/// Machine-readable copy of the subject's data in this business only.
#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/privacy-requests/{id}/export",
    tag = "privacy", operation_id = "exportPrivacySubject",
    params(("slug" = String, Path), ("id" = Uuid, Path), ExportQuery),
    responses((status = 200, body = Object), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody)))]
async fn export(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiQuery(query): ApiQuery<ExportQuery>,
) -> Result<Response, ApiError> {
    staff.require(perm::PRIVACY_MANAGE)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    let client_id = subject(&load(&mut tx, business_id, id).await?)?;
    let mut document = serde_json::Map::new();
    let notes = query.include_notes.then_some(("staffNotes", NOTES));
    for (name, sql) in SECTIONS.into_iter().chain(notes) {
        let section: Option<Option<Value>> = sqlx::query_scalar(sql)
            .bind(business_id)
            .bind(client_id)
            .fetch_optional(&mut *tx)
            .await?;
        document.insert(name.to_owned(), section.flatten().unwrap_or(Value::Null));
    }
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "privacy.exported",
        "privacy_request",
        id,
        json!({ "includeNotes": query.include_notes }),
    )
    .await?;
    tx.commit().await?;
    let attachment = (
        header::CONTENT_DISPOSITION,
        "attachment; filename=\"export.json\"",
    );
    Ok(([attachment], Json(Value::Object(document))).into_response())
}

/// Statements bound to `$1` business, `$2` client.
const ERASE_CLIENT: [&str; 9] = [
    // Stored booking responses carry the person's name.
    "UPDATE idempotency_keys SET result_body = NULL
     WHERE business_id = $1 AND result_reference IN
           (SELECT id FROM appointments WHERE business_id = $1 AND client_id = $2)",
    "UPDATE clients SET given_names = NULL, family_names = NULL, email = NULL,
            normalized_email = NULL, whatsapp_phone_e164 = NULL, address_country_code = NULL,
            address_line = NULL, address_province = NULL, address_locality = NULL,
            address_district = NULL, linked_user_id = NULL, status = 'anonymized',
            updated_at = now()
     WHERE business_id = $1 AND id = $2",
    "UPDATE client_notes SET body = '', deleted_at = COALESCE(deleted_at, now())
     WHERE business_id = $1 AND client_id = $2",
    "DELETE FROM client_contact_preferences WHERE business_id = $1 AND client_id = $2",
    "UPDATE consent_events SET phone_e164 = NULL WHERE business_id = $1 AND client_id = $2",
    "UPDATE appointments SET customer_visible_reason = NULL
     WHERE business_id = $1 AND client_id = $2",
    "UPDATE appointment_events e SET customer_visible_reason = NULL FROM appointments a
     WHERE a.business_id = e.business_id AND a.id = e.appointment_id
       AND e.business_id = $1 AND a.client_id = $2",
    "UPDATE privacy_requests SET details = NULL WHERE business_id = $1 AND client_id = $2",
    "UPDATE notification_jobs SET recipient = NULL,
            state = CASE WHEN state = 'queued' THEN 'cancelled' ELSE state END,
            updated_at = now()
     WHERE business_id = $1 AND client_id = $2",
];

/// Removes identity and contact data; appointment history stays, without a person.
/// The account is closed only when nothing else (another business, a team) uses it.
#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/privacy-requests/{id}/anonymize",
    tag = "privacy", operation_id = "anonymizePrivacySubject",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 200, body = PrivacyRequest), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody)))]
async fn anonymize(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<PrivacyRequest>, ApiError> {
    staff.require(perm::PRIVACY_MANAGE)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    // Excludes concurrent bookings for this business.
    businesses::lock_exclusive(&mut tx, business_id).await?;
    let request = open(&mut tx, business_id, id).await?;
    if request.request_type != "deletion" || request.status != "in_review" {
        return Err(ApiError::InvalidTransition);
    }
    let client_id = subject(&request)?;
    let user_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT linked_user_id FROM clients WHERE business_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(business_id)
    .bind(client_id)
    .fetch_one(&mut *tx)
    .await?;
    let upcoming: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM appointments WHERE business_id = $1 AND client_id = $2
             AND status = 'confirmed' AND blocked_end_at > now() ORDER BY start_at",
    )
    .bind(business_id)
    .bind(client_id)
    .fetch_all(&mut *tx)
    .await?;
    if !upcoming.is_empty() {
        return Err(scheduling::conflict(&staff, None, upcoming));
    }
    for statement in ERASE_CLIENT {
        sqlx::query(statement)
            .bind(business_id)
            .bind(client_id)
            .execute(&mut *tx)
            .await?;
    }
    let account_closed = match user_id {
        Some(user_id) => close_account(&mut tx, user_id).await?,
        None => false,
    };
    sqlx::query(
        "UPDATE privacy_requests SET status = 'fulfilled', resolved_at = now(),
                assigned_membership_id = $3, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(id)
    .bind(staff.membership_id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "privacy.anonymized",
        "client",
        client_id,
        json!({ "accountClosed": account_closed }),
    )
    .await?;
    let request = load(&mut tx, business_id, id).await?;
    tx.commit().await?;
    Ok(Json(request))
}

async fn close_account(conn: &mut PgConnection, user_id: Uuid) -> sqlx::Result<bool> {
    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memberships WHERE user_id = $1)
             OR EXISTS (SELECT 1 FROM clients WHERE linked_user_id = $1)",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;
    if in_use {
        return Ok(false);
    }
    for statement in [
        "UPDATE users SET email = 'anonymized+' || id || '@anonymized.invalid',
                email_normalized = 'anonymized+' || id || '@anonymized.invalid',
                display_name = '', status = 'suspended', email_verified_at = NULL,
                anonymized_at = now(), updated_at = now()
         WHERE id = $1",
        "DELETE FROM password_credentials WHERE user_id = $1",
        "DELETE FROM external_identities WHERE user_id = $1",
        "DELETE FROM identity_tokens WHERE user_id = $1",
        "DELETE FROM sessions WHERE user_id = $1",
        "UPDATE notification_jobs SET recipient = NULL, secret_ciphertext = NULL,
                secret_nonce = NULL,
                state = CASE WHEN state = 'queued' THEN 'cancelled' ELSE state END,
                updated_at = now()
         WHERE user_id = $1",
    ] {
        sqlx::query(statement)
            .bind(user_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_date_counts_business_days() {
        let zone: Tz = "America/Costa_Rica".parse().unwrap();
        // Friday 2026-12-18 noon local: five weekdays later is Friday 25.
        let received = "2026-12-18T18:00:00Z".parse().unwrap();
        assert_eq!(
            due_date(received, zone).to_rfc3339(),
            "2026-12-26T05:59:00+00:00"
        );
    }
}
