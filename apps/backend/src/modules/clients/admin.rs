//! Staff CRM. `clients.read.all` sees everything; `clients.read.assigned` sees the
//! operational contact of clients with a non-cancelled appointment with the linked
//! professional, never an address. Records are never linked or merged by email.

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, patch, post, put},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use super::{cancel_queued_whatsapp, record_consent, reset_whatsapp, Consent};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    modules::{
        access::{perm, Scope, Staff},
        appointments::{self, Appointment},
        audit, legal, scheduling,
    },
    shared::{
        pagination::{self, Page, PageQuery},
        validate::{normalize_email, Address, Errors},
    },
};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/admin/clients", get(list).post(create))
        .route("/b/{slug}/admin/clients/{id}", get(detail).patch(update))
        .route("/b/{slug}/admin/clients/{id}/archive", post(archive))
        .route("/b/{slug}/admin/clients/{id}/appointments", get(history))
        .route(
            "/b/{slug}/admin/clients/{id}/notes",
            get(notes).post(add_note),
        )
        .route(
            "/b/{slug}/admin/clients/{id}/notes/{noteId}",
            patch(edit_note).delete(delete_note),
        )
        .route(
            "/b/{slug}/admin/clients/{id}/preferences/whatsapp",
            put(whatsapp),
        )
        .route(
            "/b/{slug}/admin/clients/{id}/preferences/whatsapp/verification",
            put(verification),
        )
}

#[derive(OpenApi)]
#[openapi(paths(
    list,
    create,
    detail,
    update,
    archive,
    history,
    notes,
    add_note,
    edit_note,
    delete_note,
    whatsapp,
    verification
))]
pub struct Api;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ClientSummary {
    pub id: Uuid,
    pub display_name: String,
    pub given_names: Option<String>,
    pub family_names: Option<String>,
    pub email: Option<String>,
    pub whatsapp_phone: Option<String>,
    /// `self_service` or `staff`.
    pub origin: String,
    /// `active`, `archived` or `anonymized`.
    pub status: String,
    pub profile_complete: bool,
    /// Has an account: the email is then managed by its owner.
    pub linked: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClientDetail {
    #[serde(flatten)]
    pub client: ClientSummary,
    /// Only with full CRM permission.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<Address>,
    pub whatsapp_consent: bool,
    /// `unverified`, `pending` or `verified`; sends require `verified`.
    pub whatsapp_verification: String,
}

const SUMMARY: &str = "c.id, c.display_name, c.given_names, c.family_names, c.email,
    c.whatsapp_phone_e164 AS whatsapp_phone, c.origin, c.status,
    c.profile_completed_at IS NOT NULL AS profile_complete, c.linked_user_id IS NOT NULL AS linked";

/// Restricts to clients of professional `$2`; a null `$2` means no restriction.
const ASSIGNED: &str = "($2::uuid IS NULL OR EXISTS (SELECT 1 FROM appointments a
    WHERE a.business_id = c.business_id AND a.client_id = c.id AND a.professional_id = $2
      AND a.status <> 'cancelled'))";

/// `None` for full access, otherwise the professional whose clients are visible
/// (nil, matching nothing, without a linked professional).
fn restriction(scope: Scope) -> Option<Uuid> {
    match scope {
        Scope::All => None,
        Scope::Own { professional_id } => Some(professional_id.unwrap_or(Uuid::nil())),
    }
}

fn read_restriction(staff: &Staff) -> Result<Option<Uuid>, ApiError> {
    staff
        .scope(perm::CLIENTS_READ_ALL, perm::CLIENTS_READ_ASSIGNED)
        .map(restriction)
}

/// `NOT_FOUND` for unknown, foreign and out-of-scope clients alike.
async fn visible(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
    only: Option<Uuid>,
) -> Result<ClientSummary, ApiError> {
    sqlx::query_as(&format!(
        "SELECT {SUMMARY} FROM clients c WHERE c.business_id = $1 AND {ASSIGNED} AND c.id = $3"
    ))
    .bind(business_id)
    .bind(only)
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::NotFound)
}

type Text = Option<String>;
/// Country, line, province, locality, district.
type AddressRow = (Text, Text, Text, Text, Text);

async fn load_detail(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
    only: Option<Uuid>,
) -> Result<ClientDetail, ApiError> {
    let client = visible(conn, business_id, id, only).await?;
    let address = if only.is_none() {
        let row: AddressRow = sqlx::query_as(
            "SELECT address_country_code, address_line, address_province, address_locality,
                    address_district FROM clients WHERE business_id = $1 AND id = $2",
        )
        .bind(business_id)
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
        row.0.zip(row.1).map(|(country_code, line)| Address {
            country_code,
            line,
            province: row.2,
            locality: row.3,
            district: row.4,
        })
    } else {
        None
    };
    let (whatsapp_consent, whatsapp_verification): (bool, String) = sqlx::query_as(
        "SELECT COALESCE(bool_or(whatsapp_enabled), false),
                COALESCE(max(verification_state), 'unverified')
         FROM client_contact_preferences WHERE business_id = $1 AND client_id = $2",
    )
    .bind(business_id)
    .bind(id)
    .fetch_one(conn)
    .await?;
    Ok(ClientDetail {
        client,
        address,
        whatsapp_consent,
        whatsapp_verification,
    })
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ClientQuery {
    /// Part of a name, email or phone number.
    q: Option<String>,
    /// `active` (default), `archived` or `all`.
    status: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/clients", tag = "crm",
    operation_id = "listClients",
    params(("slug" = String, Path), ClientQuery),
    responses((status = 200, body = Page<ClientSummary>), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<ClientQuery>,
) -> Result<Json<Page<ClientSummary>>, ApiError> {
    let only = read_restriction(&staff)?;
    let (limit, after) = PageQuery {
        limit: query.limit,
        cursor: query.cursor,
    }
    .parts()?;
    let status = query.status.unwrap_or_else(|| "active".to_owned());
    if !["active", "archived", "all"].contains(&status.as_str()) {
        return Err(ApiError::field("status", "invalid"));
    }
    let q = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > 100) {
        return Err(ApiError::field("q", "too_long"));
    }
    let pattern = q.map(|q| {
        let escaped = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });
    let items: Vec<ClientSummary> = sqlx::query_as(&format!(
        "SELECT {SUMMARY} FROM clients c
         WHERE c.business_id = $1 AND {ASSIGNED}
           AND CASE $3 WHEN 'all' THEN true ELSE c.status = $3 END
           AND ($4::text IS NULL OR c.display_name ILIKE $4 OR c.email ILIKE $4
                OR c.whatsapp_phone_e164 ILIKE $4)
           AND ($5::uuid IS NULL OR (c.display_name, c.id) >
               (SELECT display_name, id FROM clients WHERE business_id = $1 AND id = $5))
         ORDER BY c.display_name, c.id LIMIT $6"
    ))
    .bind(staff.business.id)
    .bind(only)
    .bind(status)
    .bind(pattern)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |c| c.id)))
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/clients/{id}", tag = "crm",
    operation_id = "getClient",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 200, body = ClientDetail), (status = 404, body = ErrorBody)))]
async fn detail(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<ClientDetail>, ApiError> {
    let only = read_restriction(&staff)?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(
        load_detail(&mut conn, staff.business.id, id, only).await?,
    ))
}

/// Offline records may be incomplete. On update, absent fields are unchanged and an
/// empty string clears an optional one.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientInput {
    given_names: Option<String>,
    family_names: Option<String>,
    email: Option<String>,
    whatsapp_phone: Option<String>,
    address: Option<Address>,
}

#[derive(Default, sqlx::FromRow)]
struct Record {
    given_names: Option<String>,
    family_names: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    country_code: Option<String>,
    line: Option<String>,
    province: Option<String>,
    locality: Option<String>,
    district: Option<String>,
}

impl Record {
    /// Applies the input and returns the names of the fields it touched.
    fn apply(&mut self, errors: &mut Errors, input: ClientInput) -> Vec<&'static str> {
        let mut changed = Vec::new();
        let mut set =
            |name: &'static str, slot: &mut Option<String>, value: Option<String>, check: Check| {
                let Some(value) = value else { return };
                *slot = (!value.trim().is_empty()).then(|| check(errors, name, &value));
                changed.push(name);
            };
        let name: Check = |e, f, v| e.text(f, v, 120);
        set("givenNames", &mut self.given_names, input.given_names, name);
        set(
            "familyNames",
            &mut self.family_names,
            input.family_names,
            name,
        );
        set("email", &mut self.email, input.email, |e, f, v| {
            e.email(f, v)
        });
        set(
            "whatsappPhone",
            &mut self.phone,
            input.whatsapp_phone,
            |e, _, v| e.phone("whatsappPhone", v),
        );
        if let Some(address) = input.address {
            let address = errors.address(&address);
            self.country_code = Some(address.country_code);
            self.line = Some(address.line);
            self.province = address.province;
            self.locality = address.locality;
            self.district = address.district;
            changed.push("address");
        }
        changed
    }

    fn complete(&self) -> bool {
        self.given_names.is_some()
            && self.family_names.is_some()
            && self.email.is_some()
            && self.phone.is_some()
            && self.line.is_some()
    }
}

type Check = fn(&mut Errors, &str, &str) -> String;

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/clients", tag = "crm",
    operation_id = "createClient",
    params(("slug" = String, Path)), request_body = ClientInput,
    responses((status = 201, body = ClientDetail), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn create(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<ClientInput>,
) -> Result<(StatusCode, Json<ClientDetail>), ApiError> {
    staff.require(perm::CLIENTS_WRITE_ALL)?;
    let mut record = Record::default();
    let mut errors = Errors::default();
    let fields = record.apply(&mut errors, body);
    if record.given_names.is_none() {
        errors.add("givenNames", "required");
    }
    errors.finish()?;
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO clients
             (business_id, given_names, family_names, email, normalized_email, whatsapp_phone_e164,
              address_country_code, address_line, address_province, address_locality,
              address_district, origin, profile_completed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'staff',
                 CASE WHEN $12 THEN now() END)
         RETURNING id",
    )
    .bind(staff.business.id)
    .bind(&record.given_names)
    .bind(&record.family_names)
    .bind(&record.email)
    .bind(record.email.as_deref().map(normalize_email))
    .bind(&record.phone)
    .bind(&record.country_code)
    .bind(&record.line)
    .bind(&record.province)
    .bind(&record.locality)
    .bind(&record.district)
    .bind(record.complete())
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "client.created",
        "client",
        id,
        json!({ "fields": fields }),
    )
    .await?;
    let detail = load_detail(&mut tx, staff.business.id, id, None).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Locks a client of this business: account, status and whether it was completed.
async fn lock(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
) -> Result<(Option<Uuid>, String, bool), ApiError> {
    sqlx::query_as(
        "SELECT linked_user_id, status, profile_completed_at IS NOT NULL
         FROM clients WHERE business_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(business_id)
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::NotFound)
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/clients/{id}", tag = "crm",
    operation_id = "updateClient",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = ClientInput,
    responses((status = 200, body = ClientDetail), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn update(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<ClientInput>,
) -> Result<Json<ClientDetail>, ApiError> {
    staff.require(perm::CLIENTS_WRITE_ALL)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    let (linked, status, completed) = lock(&mut tx, business_id, id).await?;
    if status == "anonymized" {
        return Err(ApiError::InvalidTransition);
    }
    let mut record: Record = sqlx::query_as(
        "SELECT given_names, family_names, email, whatsapp_phone_e164 AS phone,
                address_country_code AS country_code, address_line AS line,
                address_province AS province, address_locality AS locality,
                address_district AS district
         FROM clients WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let (old_email, old_phone) = (record.email.clone(), record.phone.clone());
    let mut errors = Errors::default();
    let fields = record.apply(&mut errors, body);
    if record.given_names.is_none() {
        errors.add("givenNames", "required");
    }
    if linked.is_some() && record.email != old_email {
        errors.add("email", "immutable");
    }
    if completed {
        for (field, value) in [
            ("familyNames", &record.family_names),
            ("email", &record.email),
            ("whatsappPhone", &record.phone),
        ] {
            if value.is_none() {
                errors.add(field, "required");
            }
        }
    }
    errors.finish()?;
    // Only the account owner completes a self-service profile.
    sqlx::query(
        "UPDATE clients SET given_names = $3, family_names = $4, email = $5, normalized_email = $6,
             whatsapp_phone_e164 = $7, address_country_code = $8, address_line = $9,
             address_province = $10, address_locality = $11, address_district = $12,
             profile_completed_at = CASE
                 WHEN linked_user_id IS NOT NULL OR profile_completed_at IS NOT NULL
                     THEN profile_completed_at
                 WHEN $13 THEN now() END,
             updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(id)
    .bind(&record.given_names)
    .bind(&record.family_names)
    .bind(&record.email)
    .bind(record.email.as_deref().map(normalize_email))
    .bind(&record.phone)
    .bind(&record.country_code)
    .bind(&record.line)
    .bind(&record.province)
    .bind(&record.locality)
    .bind(&record.district)
    .bind(record.complete())
    .execute(&mut *tx)
    .await?;
    if record.phone != old_phone {
        reset_whatsapp(
            &mut tx,
            business_id,
            id,
            linked,
            staff.user_id,
            "phone_changed",
        )
        .await?;
    }
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "client.updated",
        "client",
        id,
        json!({ "fields": fields }),
    )
    .await?;
    let detail = load_detail(&mut tx, business_id, id, None).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/clients/{id}/archive", tag = "crm",
    operation_id = "archiveClient",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn archive(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::CLIENTS_WRITE_ALL)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    let (_, status, _) = lock(&mut tx, business_id, id).await?;
    if status == "anonymized" {
        return Err(ApiError::InvalidTransition);
    }
    let upcoming: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM appointments WHERE business_id = $1 AND client_id = $2
             AND status = 'confirmed' AND blocked_end_at > now() ORDER BY start_at",
    )
    .bind(business_id)
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    if !upcoming.is_empty() {
        return Err(scheduling::conflict(&staff, None, upcoming));
    }
    sqlx::query(
        "UPDATE clients SET status = 'archived', updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    cancel_queued_whatsapp(&mut tx, business_id, id, "client_archived").await?;
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "client.archived",
        "client",
        id,
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Assigned scope sees only the visits with its own professional.
#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/clients/{id}/appointments", tag = "crm",
    operation_id = "listClientAppointments",
    params(("slug" = String, Path), ("id" = Uuid, Path), PageQuery),
    responses((status = 200, body = Page<Appointment>), (status = 404, body = ErrorBody)))]
async fn history(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<Appointment>>, ApiError> {
    let only = read_restriction(&staff)?;
    let (limit, after) = query.parts()?;
    let mut conn = state.pool.acquire().await?;
    visible(&mut conn, staff.business.id, id, only).await?;
    Ok(Json(
        appointments::client_history(&mut conn, staff.business.id, id, only, limit, after).await?,
    ))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ClientNote {
    pub id: Uuid,
    pub body: String,
    pub author_membership_id: Uuid,
    pub author_name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteRequest {
    /// Plain text, up to 4000 characters.
    body: String,
}

impl NoteRequest {
    fn text(self) -> Result<String, ApiError> {
        let body = self.body.trim().to_owned();
        if body.is_empty() {
            Err(ApiError::field("body", "required"))
        } else if body.chars().count() > 4000 {
            Err(ApiError::field("body", "too_long"))
        } else if body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            Err(ApiError::field("body", "invalid"))
        } else {
            Ok(body)
        }
    }
}

const NOTE: &str = "n.id, n.body, n.author_membership_id, u.display_name AS author_name,
    n.created_at, n.updated_at
    FROM client_notes n
    JOIN memberships m ON m.business_id = n.business_id AND m.id = n.author_membership_id
    JOIN users u ON u.id = m.user_id";

/// Checks the note permission for this client. `true` means unrestricted.
async fn note_access(
    conn: &mut PgConnection,
    staff: &Staff,
    client_id: Uuid,
    (all, assigned): (&str, &str),
) -> Result<bool, ApiError> {
    let scope = staff.scope(all, assigned)?;
    visible(conn, staff.business.id, client_id, restriction(scope)).await?;
    Ok(scope == Scope::All)
}

const NOTES_READ: (&str, &str) = (
    perm::CLIENTS_NOTES_READ_ALL,
    perm::CLIENTS_NOTES_READ_ASSIGNED,
);
const NOTES_WRITE: (&str, &str) = (
    perm::CLIENTS_NOTES_WRITE_ALL,
    perm::CLIENTS_NOTES_WRITE_ASSIGNED,
);

async fn find_note(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
) -> Result<ClientNote, ApiError> {
    Ok(sqlx::query_as(&format!(
        "SELECT {NOTE} WHERE n.business_id = $1 AND n.id = $2"
    ))
    .bind(business_id)
    .bind(id)
    .fetch_one(conn)
    .await?)
}

async fn audit_note(
    conn: &mut PgConnection,
    staff: &Staff,
    action: &str,
    note_id: Uuid,
    client_id: Uuid,
) -> sqlx::Result<()> {
    audit::record(
        conn,
        staff.business.id,
        Some(staff.user_id),
        action,
        "client_note",
        note_id,
        json!({ "clientId": client_id }),
    )
    .await
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/clients/{id}/notes", tag = "crm",
    operation_id = "listClientNotes",
    params(("slug" = String, Path), ("id" = Uuid, Path), PageQuery),
    responses((status = 200, body = Page<ClientNote>), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody)))]
async fn notes(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<ClientNote>>, ApiError> {
    let (limit, after) = query.parts()?;
    let mut conn = state.pool.acquire().await?;
    note_access(&mut conn, &staff, id, NOTES_READ).await?;
    let items: Vec<ClientNote> = sqlx::query_as(&format!(
        "SELECT {NOTE}
         WHERE n.business_id = $1 AND n.client_id = $2 AND n.deleted_at IS NULL
           AND ($3::uuid IS NULL OR (n.created_at, n.id) <
               (SELECT created_at, id FROM client_notes WHERE business_id = $1 AND id = $3))
         ORDER BY n.created_at DESC, n.id DESC LIMIT $4"
    ))
    .bind(staff.business.id)
    .bind(id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(pagination::page(items, limit, |n| n.id)))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/clients/{id}/notes", tag = "crm",
    operation_id = "createClientNote",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = NoteRequest,
    responses((status = 201, body = ClientNote), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn add_note(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<NoteRequest>,
) -> Result<(StatusCode, Json<ClientNote>), ApiError> {
    let mut tx = state.pool.begin().await?;
    note_access(&mut tx, &staff, id, NOTES_WRITE).await?;
    let text = body.text()?;
    // Nothing new is recorded about an erased person.
    if lock(&mut tx, staff.business.id, id).await?.1 == "anonymized" {
        return Err(ApiError::InvalidTransition);
    }
    let note_id: Uuid = sqlx::query_scalar(
        "INSERT INTO client_notes (business_id, client_id, author_membership_id, body)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(staff.membership_id)
    .bind(text)
    .fetch_one(&mut *tx)
    .await?;
    audit_note(&mut tx, &staff, "client_note.created", note_id, id).await?;
    let note = find_note(&mut tx, staff.business.id, note_id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(note)))
}

/// Assigned-scope writers may only change their own notes.
async fn lock_note(
    conn: &mut PgConnection,
    staff: &Staff,
    client_id: Uuid,
    note_id: Uuid,
) -> Result<(), ApiError> {
    let unrestricted = note_access(conn, staff, client_id, NOTES_WRITE).await?;
    let author: Uuid = sqlx::query_scalar(
        "SELECT author_membership_id FROM client_notes
         WHERE business_id = $1 AND client_id = $2 AND id = $3 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(staff.business.id)
    .bind(client_id)
    .bind(note_id)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::NotFound)?;
    if !unrestricted && author != staff.membership_id {
        return Err(ApiError::Forbidden);
    }
    Ok(())
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/clients/{id}/notes/{noteId}", tag = "crm",
    operation_id = "updateClientNote",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("noteId" = Uuid, Path)),
    request_body = NoteRequest,
    responses((status = 200, body = ClientNote), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn edit_note(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id, note_id)): ApiPath<(String, Uuid, Uuid)>,
    ApiJson(body): ApiJson<NoteRequest>,
) -> Result<Json<ClientNote>, ApiError> {
    let mut tx = state.pool.begin().await?;
    lock_note(&mut tx, &staff, id, note_id).await?;
    let text = body.text()?;
    sqlx::query(
        "UPDATE client_notes SET body = $3, updated_at = now() WHERE business_id = $1 AND id = $2",
    )
    .bind(staff.business.id)
    .bind(note_id)
    .bind(text)
    .execute(&mut *tx)
    .await?;
    audit_note(&mut tx, &staff, "client_note.updated", note_id, id).await?;
    let note = find_note(&mut tx, staff.business.id, note_id).await?;
    tx.commit().await?;
    Ok(Json(note))
}

/// The body is erased; only the fact and its author remain.
#[utoipa::path(delete, path = "/api/v1/b/{slug}/admin/clients/{id}/notes/{noteId}", tag = "crm",
    operation_id = "deleteClientNote",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("noteId" = Uuid, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn delete_note(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id, note_id)): ApiPath<(String, Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool.begin().await?;
    lock_note(&mut tx, &staff, id, note_id).await?;
    sqlx::query(
        "UPDATE client_notes SET body = '', deleted_at = now(), updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(staff.business.id)
    .bind(note_id)
    .execute(&mut *tx)
    .await?;
    audit_note(&mut tx, &staff, "client_note.deleted", note_id, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// How the person expressed the choice to staff.
#[derive(Deserialize, Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceMethod {
    InPerson,
    PhoneCall,
    WrittenForm,
    Message,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StaffWhatsappRequest {
    granted: bool,
    /// Current WhatsApp notice; required to grant.
    notice_document_id: Option<Uuid>,
    /// The destination confirmed with the person; required to grant.
    phone: Option<String>,
    /// Required to grant.
    evidence_method: Option<EvidenceMethod>,
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/clients/{id}/preferences/whatsapp", tag = "crm",
    operation_id = "setClientWhatsappPreference",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = StaffWhatsappRequest,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn whatsapp(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<StaffWhatsappRequest>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::CLIENTS_WRITE_ALL)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    let (linked, status, _) = lock(&mut tx, business_id, id).await?;
    let phone: Option<String> = sqlx::query_scalar(
        "SELECT whatsapp_phone_e164 FROM clients WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let grant = if body.granted {
        if status != "active" {
            return Err(ApiError::InvalidTransition);
        }
        let documents = legal::current_documents(
            &mut tx,
            state.config.app_env,
            &staff.business,
            &staff.business.locale,
        )
        .await?;
        let notice = documents
            .iter()
            .find(|d| d.kind == "whatsapp_notice" && Some(d.id) == body.notice_document_id);
        let mut errors = Errors::default();
        if notice.is_none() {
            errors.add("noticeDocumentId", "stale");
        }
        if phone.is_none() || body.phone != phone {
            errors.add("phone", "mismatch");
        }
        if body.evidence_method.is_none() {
            errors.add("evidenceMethod", "required");
        }
        errors.finish()?;
        notice.map(|n| n.id).zip(phone.as_deref())
    } else {
        cancel_queued_whatsapp(&mut tx, business_id, id, "consent_revoked").await?;
        None
    };
    let consent = Consent {
        business_id,
        client_id: id,
        user_id: linked,
        actor_user_id: Some(staff.user_id),
        source: "staff_recorded",
        evidence: json!({ "method": body.evidence_method }),
    };
    record_consent(&mut tx, consent, grant).await?;
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "client.whatsapp_changed",
        "client",
        id,
        json!({ "granted": body.granted }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WhatsappVerificationRequest {
    /// False withdraws a verification.
    verified: bool,
    /// The number whose ownership was confirmed; must equal the stored one.
    phone: Option<String>,
    /// How ownership was confirmed; required to verify.
    method: Option<EvidenceMethod>,
}

/// Staff-assisted proof that the client controls the number. Consent is separate.
#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/clients/{id}/preferences/whatsapp/verification",
    tag = "crm", operation_id = "setClientWhatsappVerification",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = WhatsappVerificationRequest,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn verification(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<WhatsappVerificationRequest>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::CLIENTS_WRITE_ALL)?;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    let (_, status, _) = lock(&mut tx, business_id, id).await?;
    let phone: Option<String> = sqlx::query_scalar(
        "SELECT whatsapp_phone_e164 FROM clients WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let verified = if body.verified {
        if status != "active" {
            return Err(ApiError::InvalidTransition);
        }
        let mut errors = Errors::default();
        if phone.is_none() || body.phone != phone {
            errors.add("phone", "mismatch");
        }
        if body.method.is_none() {
            errors.add("method", "required");
        }
        errors.finish()?;
        phone
    } else {
        cancel_queued_whatsapp(&mut tx, business_id, id, "verification_withdrawn").await?;
        None
    };
    sqlx::query(
        "INSERT INTO client_contact_preferences
             (business_id, client_id, verification_state, verified_phone_e164, verified_at)
         VALUES ($1, $2, CASE WHEN $3::text IS NULL THEN 'unverified' ELSE 'verified' END, $3,
                 CASE WHEN $3::text IS NULL THEN NULL ELSE now() END)
         ON CONFLICT (business_id, client_id) DO UPDATE SET
             verification_state = EXCLUDED.verification_state,
             verified_phone_e164 = EXCLUDED.verified_phone_e164,
             verified_at = EXCLUDED.verified_at, revised_at = now()",
    )
    .bind(business_id)
    .bind(id)
    .bind(verified)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "client.whatsapp_verification_changed",
        "client",
        id,
        json!({ "verified": body.verified, "method": body.method }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
