//! Services and specialties. Nothing is hard deleted.

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    modules::{
        access::{perm, Staff},
        audit, businesses,
    },
    shared::{
        pagination::{self, Page, PageQuery},
        validate::Errors,
    },
};

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub default_duration_minutes: Option<i32>,
    pub price_minor: Option<i64>,
    pub currency: Option<String>,
    pub active: bool,
    pub version: i32,
}

const COLUMNS: &str = "id, name, description, default_duration_minutes,
    default_price_minor AS price_minor, currency::text AS currency, active, version";

/// Distinguishes an omitted field (keep) from an explicit `null` (clear).
fn nullable<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServiceRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Editor suggestion only; every assignment stores its own duration.
    #[serde(default, deserialize_with = "nullable")]
    pub default_duration_minutes: Option<Option<i32>>,
    /// Minor units of the business currency.
    #[serde(default, deserialize_with = "nullable")]
    pub price_minor: Option<Option<i64>>,
    pub active: Option<bool>,
}

/// Plain multi-line text of at most 2000 characters.
pub(super) fn long_text(errors: &mut Errors, field: &str, value: &str) -> String {
    let value = value.trim().to_owned();
    if value.chars().count() > 2000 {
        errors.add(field, "too_long");
    } else if value.chars().any(|c| c.is_control() && c != '\n') {
        errors.add(field, "invalid");
    }
    value
}

fn merge(errors: &mut Errors, service: &mut Service, body: ServiceRequest, currency: &str) {
    if let Some(name) = body.name {
        service.name = errors.text("name", &name, 120);
    }
    if let Some(text) = body.description {
        service.description = long_text(errors, "description", &text);
    }
    if let Some(duration) = body.default_duration_minutes {
        if duration.is_some_and(|d| !(1..=1440).contains(&d)) {
            errors.add("defaultDurationMinutes", "out_of_range");
        }
        service.default_duration_minutes = duration;
    }
    if let Some(price) = body.price_minor {
        if price.is_some_and(|p| !(0..=1_000_000_000_000).contains(&p)) {
            errors.add("priceMinor", "out_of_range");
        }
        service.price_minor = price;
        service.currency = price.map(|_| currency.to_owned());
    }
    if let Some(active) = body.active {
        service.active = active;
    }
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/services", tag = "catalog",
    operation_id = "listServices",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<Service>), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<Service>>, ApiError> {
    staff.require(perm::CATALOG_READ)?;
    let (limit, after) = query.parts()?;
    let items: Vec<Service> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM services
         WHERE business_id = $1 AND ($2::uuid IS NULL OR (name, id) >
               (SELECT name, id FROM services WHERE business_id = $1 AND id = $2))
         ORDER BY name, id LIMIT $3"
    ))
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |s| s.id)))
}

async fn record(
    conn: &mut PgConnection,
    staff: &Staff,
    action: &str,
    entity: &str,
    id: Uuid,
) -> sqlx::Result<()> {
    audit::record(
        conn,
        staff.business.id,
        Some(staff.user_id),
        action,
        entity,
        id,
        json!({}),
    )
    .await
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/services", tag = "catalog",
    operation_id = "createService",
    params(("slug" = String, Path)), request_body = ServiceRequest,
    responses((status = 201, body = Service), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn create(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<ServiceRequest>,
) -> Result<(StatusCode, Json<Service>), ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut tx = state.pool.begin().await?;
    let policy = businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let mut errors = Errors::default();
    if body.name.is_none() {
        errors.add("name", "required");
    }
    let mut service = Service {
        id: Uuid::new_v4(),
        name: String::new(),
        description: String::new(),
        default_duration_minutes: None,
        price_minor: None,
        currency: None,
        active: true,
        version: 1,
    };
    merge(&mut errors, &mut service, body, &policy.currency);
    errors.finish()?;
    sqlx::query(
        "INSERT INTO services (id, business_id, name, description, default_duration_minutes,
             default_price_minor, currency, active)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(service.id)
    .bind(staff.business.id)
    .bind(&service.name)
    .bind(&service.description)
    .bind(service.default_duration_minutes)
    .bind(service.price_minor)
    .bind(&service.currency)
    .bind(service.active)
    .execute(&mut *tx)
    .await?;
    record(&mut tx, &staff, "service.created", "service", service.id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(service)))
}

async fn apply(
    state: &AppState,
    staff: &Staff,
    id: Uuid,
    body: ServiceRequest,
) -> Result<Service, ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut tx = state.pool.begin().await?;
    let policy = businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let mut service: Service = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM services WHERE business_id = $1 AND id = $2"
    ))
    .bind(staff.business.id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let was_active = service.active;
    let mut errors = Errors::default();
    merge(&mut errors, &mut service, body, &policy.currency);
    errors.finish()?;
    if was_active && !service.active {
        super::reject_booked(&mut tx, staff, None, Some(&[id])).await?;
    }
    service.version += 1;
    sqlx::query(
        "UPDATE services SET name = $3, description = $4, default_duration_minutes = $5,
             default_price_minor = $6, currency = $7, active = $8, version = $9, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(&service.name)
    .bind(&service.description)
    .bind(service.default_duration_minutes)
    .bind(service.price_minor)
    .bind(&service.currency)
    .bind(service.active)
    .bind(service.version)
    .execute(&mut *tx)
    .await?;
    record(&mut tx, staff, "service.updated", "service", id).await?;
    tx.commit().await?;
    Ok(service)
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/services/{id}", tag = "catalog",
    operation_id = "updateService",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = ServiceRequest,
    responses((status = 200, body = Service), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<ServiceRequest>,
) -> Result<Json<Service>, ApiError> {
    Ok(Json(apply(&state, &staff, id, body).await?))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/services/{id}/deactivate", tag = "catalog",
    operation_id = "deactivateService",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn deactivate(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let body = ServiceRequest {
        active: Some(false),
        ..ServiceRequest::default()
    };
    apply(&state, &staff, id, body).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Specialty {
    pub id: Uuid,
    pub name: String,
    pub active: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecialtyRequest {
    pub name: Option<String>,
    pub active: Option<bool>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/specialties", tag = "catalog",
    operation_id = "listSpecialties",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<Specialty>), (status = 403, body = ErrorBody)))]
pub async fn list_specialties(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<Specialty>>, ApiError> {
    staff.require(perm::CATALOG_READ)?;
    let (limit, after) = query.parts()?;
    let items: Vec<Specialty> = sqlx::query_as(
        "SELECT id, name, active FROM specialties
         WHERE business_id = $1 AND ($2::uuid IS NULL OR (name, id) >
               (SELECT name, id FROM specialties WHERE business_id = $1 AND id = $2))
         ORDER BY name, id LIMIT $3",
    )
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |s| s.id)))
}

fn duplicate_name(error: sqlx::Error) -> ApiError {
    match &error {
        sqlx::Error::Database(db) if db.constraint() == Some("specialties_name_key") => {
            ApiError::field("name", "duplicate")
        }
        _ => error.into(),
    }
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/specialties", tag = "catalog",
    operation_id = "createSpecialty",
    params(("slug" = String, Path)), request_body = SpecialtyRequest,
    responses((status = 201, body = Specialty), (status = 422, body = ErrorBody)))]
pub async fn create_specialty(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<SpecialtyRequest>,
) -> Result<(StatusCode, Json<Specialty>), ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut errors = Errors::default();
    let name = errors.text("name", body.name.as_deref().unwrap_or_default(), 80);
    errors.finish()?;
    let mut tx = state.pool.begin().await?;
    let specialty: Specialty = sqlx::query_as(
        "INSERT INTO specialties (business_id, name, active) VALUES ($1, $2, $3)
         RETURNING id, name, active",
    )
    .bind(staff.business.id)
    .bind(name)
    .bind(body.active.unwrap_or(true))
    .fetch_one(&mut *tx)
    .await
    .map_err(duplicate_name)?;
    let id = specialty.id;
    record(&mut tx, &staff, "specialty.created", "specialty", id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(specialty)))
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/specialties/{id}", tag = "catalog",
    operation_id = "updateSpecialty",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = SpecialtyRequest,
    responses((status = 200, body = Specialty), (status = 404, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn update_specialty(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<SpecialtyRequest>,
) -> Result<Json<Specialty>, ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut errors = Errors::default();
    let name = body.name.map(|n| errors.text("name", &n, 80));
    errors.finish()?;
    let mut tx = state.pool.begin().await?;
    let specialty: Specialty = sqlx::query_as(
        "UPDATE specialties SET name = COALESCE($3, name), active = COALESCE($4, active),
             updated_at = now()
         WHERE business_id = $1 AND id = $2 RETURNING id, name, active",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(name)
    .bind(body.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(duplicate_name)?;
    record(&mut tx, &staff, "specialty.updated", "specialty", id).await?;
    tx.commit().await?;
    Ok(Json(specialty))
}
