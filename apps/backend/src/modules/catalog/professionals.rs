//! Professional profiles, specialty links and per-service duration assignments.

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use super::services::long_text;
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
pub struct Assignment {
    #[serde(skip)]
    pub professional_id: Uuid,
    pub service_id: Uuid,
    pub duration_minutes: i32,
    pub price_minor: Option<i64>,
    pub currency: Option<String>,
    pub active: bool,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Professional {
    pub id: Uuid,
    pub membership_id: Option<Uuid>,
    pub public_display_name: String,
    pub bio: String,
    pub public_profile_published: bool,
    pub publication_authorized_at: Option<DateTime<Utc>>,
    pub photo_consent_recorded_at: Option<DateTime<Utc>>,
    #[serde(skip)]
    pub photo_asset_id: Option<Uuid>,
    pub active: bool,
    pub version: i32,
    pub schedule_version: i32,
    pub specialty_ids: Vec<Uuid>,
    #[sqlx(skip)]
    pub services: Vec<Assignment>,
    /// Only while the photo is publicly served.
    #[sqlx(skip)]
    pub photo_url: Option<String>,
    #[sqlx(skip)]
    pub has_photo: bool,
}

const COLUMNS: &str = "p.id, p.membership_id, p.public_display_name, p.bio,
    p.public_profile_published, p.publication_authorized_at, p.photo_consent_recorded_at,
    p.photo_asset_id, p.active, p.version, p.schedule_version,
    ARRAY(SELECT specialty_id FROM professional_specialties s
          WHERE s.business_id = p.business_id AND s.professional_id = p.id AND s.active)
        AS specialty_ids";

async fn complete(
    conn: &mut PgConnection,
    staff: &Staff,
    items: &mut [Professional],
) -> sqlx::Result<()> {
    let ids: Vec<Uuid> = items.iter().map(|p| p.id).collect();
    let assignments: Vec<Assignment> = sqlx::query_as(
        "SELECT professional_id, service_id, duration_minutes, price_minor,
                currency::text AS currency, active
         FROM professional_services WHERE business_id = $1 AND professional_id = ANY($2)
         ORDER BY service_id",
    )
    .bind(staff.business.id)
    .bind(&ids)
    .fetch_all(conn)
    .await?;
    for assignment in assignments {
        if let Some(p) = items
            .iter_mut()
            .find(|p| p.id == assignment.professional_id)
        {
            p.services.push(assignment);
        }
    }
    for p in items {
        p.has_photo = p.photo_asset_id.is_some();
        p.photo_url = p
            .photo_asset_id
            .filter(|_| p.active && p.public_profile_published)
            .map(|asset| super::photo_url(&staff.business.slug, p.id, asset));
    }
    Ok(())
}

async fn find(conn: &mut PgConnection, staff: &Staff, id: Uuid) -> Result<Professional, ApiError> {
    let mut found: Professional = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM professionals p WHERE p.business_id = $1 AND p.id = $2"
    ))
    .bind(staff.business.id)
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    complete(conn, staff, std::slice::from_mut(&mut found)).await?;
    Ok(found)
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/professionals", tag = "catalog",
    operation_id = "listProfessionals",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<Professional>), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<Professional>>, ApiError> {
    staff.require(perm::CATALOG_READ)?;
    let (limit, after) = query.parts()?;
    let mut conn = state.pool.acquire().await?;
    let mut items: Vec<Professional> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM professionals p
         WHERE p.business_id = $1 AND ($2::uuid IS NULL OR (p.public_display_name, p.id) >
               (SELECT public_display_name, id FROM professionals
                WHERE business_id = $1 AND id = $2))
         ORDER BY p.public_display_name, p.id LIMIT $3"
    ))
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&mut *conn)
    .await?;
    complete(&mut conn, &staff, &mut items).await?;
    Ok(Json(pagination::page(items, limit, |p| p.id)))
}

#[derive(Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfessionalRequest {
    pub public_display_name: Option<String>,
    pub bio: Option<String>,
    pub public_profile_published: Option<bool>,
    /// The professional authorized the public profile; recorded once with a timestamp.
    #[serde(default)]
    pub publication_authorized: bool,
    /// Owner only, because it grants that member `own` access. `null` unlinks.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Uuid>)]
    pub membership_id: Option<Option<Uuid>>,
    pub active: Option<bool>,
}

/// Tells an explicit `null` apart from an absent field.
fn present<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::<Uuid>::deserialize(value).map(Some)
}

async fn save(
    state: &AppState,
    staff: &Staff,
    id: Option<Uuid>,
    body: ProfessionalRequest,
) -> Result<Professional, ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut tx = state.pool.begin().await?;
    businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let current = match id {
        Some(id) => Some(find(&mut tx, staff, id).await?),
        None => None,
    };
    let current = current.as_ref();
    let mut errors = Errors::default();
    let name = match body.public_display_name {
        Some(name) => errors.text("publicDisplayName", &name, 120),
        None => match current {
            Some(c) => c.public_display_name.clone(),
            None => {
                errors.add("publicDisplayName", "required");
                String::new()
            }
        },
    };
    let bio = match body.bio {
        Some(bio) => long_text(&mut errors, "bio", &bio),
        None => current.map(|c| c.bio.clone()).unwrap_or_default(),
    };
    let published = body
        .public_profile_published
        .unwrap_or_else(|| current.is_some_and(|c| c.public_profile_published));
    let authorized_at = current
        .and_then(|c| c.publication_authorized_at)
        .or_else(|| body.publication_authorized.then(Utc::now));
    if published && authorized_at.is_none() {
        errors.add("publicationAuthorized", "required");
    }
    let active = body
        .active
        .unwrap_or_else(|| current.is_none_or(|c| c.active));
    let linked = current.and_then(|c| c.membership_id);
    let membership = body.membership_id.unwrap_or(linked);
    if membership != linked {
        staff.require_owner()?;
    }
    if let Some(membership) = body.membership_id.flatten() {
        let free: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM memberships WHERE business_id = $1 AND id = $2)
             AND NOT EXISTS (SELECT 1 FROM professionals WHERE business_id = $1
                             AND membership_id = $2 AND ($3::uuid IS NULL OR id <> $3))",
        )
        .bind(staff.business.id)
        .bind(membership)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if !free {
            errors.add("membershipId", "invalid");
        }
    }
    errors.finish()?;
    if current.is_some_and(|c| c.active) && !active {
        super::reject_booked(&mut tx, staff, id, None).await?;
    }
    let saved: Uuid = sqlx::query_scalar(if id.is_some() {
        "UPDATE professionals SET public_display_name = $3, bio = $4, public_profile_published = $5,
             publication_authorized_at = $6, membership_id = $7, active = $8,
             version = version + 1, updated_at = now()
         WHERE business_id = $1 AND id = $2 RETURNING id"
    } else {
        "INSERT INTO professionals (business_id, id, public_display_name, bio,
             public_profile_published, publication_authorized_at, membership_id, active)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id"
    })
    .bind(staff.business.id)
    .bind(id.unwrap_or_else(Uuid::new_v4))
    .bind(name)
    .bind(bio)
    .bind(published)
    .bind(authorized_at)
    .bind(membership)
    .bind(active)
    .fetch_one(&mut *tx)
    .await?;
    let action = if id.is_some() {
        "professional.updated"
    } else {
        "professional.created"
    };
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        action,
        "professional",
        saved,
        json!({ "published": published, "active": active }),
    )
    .await?;
    let result = find(&mut tx, staff, saved).await?;
    tx.commit().await?;
    Ok(result)
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/professionals", tag = "catalog",
    operation_id = "createProfessional",
    params(("slug" = String, Path)), request_body = ProfessionalRequest,
    responses((status = 201, body = Professional), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<ProfessionalRequest>,
) -> Result<(StatusCode, Json<Professional>), ApiError> {
    Ok((
        StatusCode::CREATED,
        Json(save(&state, &staff, None, body).await?),
    ))
}

#[utoipa::path(patch, path = "/api/v1/b/{slug}/admin/professionals/{id}", tag = "catalog",
    operation_id = "updateProfessional",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = ProfessionalRequest,
    responses((status = 200, body = Professional), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<ProfessionalRequest>,
) -> Result<Json<Professional>, ApiError> {
    Ok(Json(save(&state, &staff, Some(id), body).await?))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/professionals/{id}/deactivate",
    tag = "catalog", operation_id = "deactivateProfessional",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn deactivate(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let body = ProfessionalRequest {
        active: Some(false),
        ..ProfessionalRequest::default()
    };
    save(&state, &staff, Some(id), body).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn require_professional(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
) -> Result<(), ApiError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM professionals WHERE business_id = $1 AND id = $2 FOR NO KEY UPDATE",
    )
    .bind(business_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    found.map(|_| ()).ok_or(ApiError::NotFound)
}

fn distinct(ids: &[Uuid]) -> bool {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    sorted.windows(2).all(|w| w[0] != w[1])
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpecialtiesRequest {
    pub specialty_ids: Vec<Uuid>,
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/professionals/{id}/specialties",
    tag = "catalog", operation_id = "setProfessionalSpecialties",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = SpecialtiesRequest,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_specialties(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<SpecialtiesRequest>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let ids = body.specialty_ids;
    let mut tx = state.pool.begin().await?;
    businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    require_professional(&mut tx, staff.business.id, id).await?;
    let known: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM specialties WHERE business_id = $1 AND id = ANY($2)",
    )
    .bind(staff.business.id)
    .bind(&ids)
    .fetch_one(&mut *tx)
    .await?;
    if ids.len() > 30 || !distinct(&ids) || known != ids.len() as i64 {
        return Err(ApiError::field("specialtyIds", "invalid"));
    }
    sqlx::query(
        "DELETE FROM professional_specialties WHERE business_id = $1 AND professional_id = $2",
    )
    .bind(staff.business.id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO professional_specialties (business_id, professional_id, specialty_id)
         SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "professional.specialties_replaced",
        "professional",
        id,
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssignmentRequest {
    pub service_id: Uuid,
    pub duration_minutes: i32,
    pub price_minor: Option<i64>,
    pub currency: Option<String>,
    #[serde(default = "yes")]
    pub active: bool,
}

fn yes() -> bool {
    true
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/professionals/{id}/services",
    tag = "catalog", operation_id = "setProfessionalServices",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    request_body = Vec<AssignmentRequest>,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn set_services(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<Vec<AssignmentRequest>>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut tx = state.pool.begin().await?;
    let policy = businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    require_professional(&mut tx, staff.business.id, id).await?;
    let ids: Vec<Uuid> = body.iter().map(|a| a.service_id).collect();
    let known: i64 =
        sqlx::query_scalar("SELECT count(*) FROM services WHERE business_id = $1 AND id = ANY($2)")
            .bind(staff.business.id)
            .bind(&ids)
            .fetch_one(&mut *tx)
            .await?;
    let mut errors = Errors::default();
    if body.len() > 200 || !distinct(&ids) || known != ids.len() as i64 {
        errors.add("serviceId", "invalid");
    }
    for item in &body {
        if !(1..=1440).contains(&item.duration_minutes) {
            errors.add("durationMinutes", "out_of_range");
        }
        if item
            .price_minor
            .is_some_and(|p| !(0..=1_000_000_000_000).contains(&p))
        {
            errors.add("priceMinor", "out_of_range");
        }
        // Prices are always in the business currency.
        if item
            .currency
            .as_ref()
            .is_some_and(|c| item.price_minor.is_none() || *c != policy.currency)
        {
            errors.add("currency", "invalid");
        }
    }
    errors.finish()?;
    let kept: Vec<Uuid> = body
        .iter()
        .filter(|a| a.active)
        .map(|a| a.service_id)
        .collect();
    let removed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT service_id FROM professional_services
         WHERE business_id = $1 AND professional_id = $2 AND active AND NOT service_id = ANY($3)",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(&kept)
    .fetch_all(&mut *tx)
    .await?;
    if !removed.is_empty() {
        super::reject_booked(&mut tx, &staff, Some(id), Some(&removed)).await?;
    }
    sqlx::query(
        "DELETE FROM professional_services
         WHERE business_id = $1 AND professional_id = $2 AND NOT service_id = ANY($3)",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    for item in &body {
        // The version moves only on a real change, so quotes stay stable otherwise.
        sqlx::query(
            "INSERT INTO professional_services AS s (business_id, professional_id, service_id,
                 active, duration_minutes, price_minor, currency)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (business_id, professional_id, service_id) DO UPDATE
             SET active = $4, duration_minutes = $5, price_minor = $6, currency = $7,
                 version = s.version + 1, updated_at = now()
             WHERE (s.active, s.duration_minutes, s.price_minor)
                   IS DISTINCT FROM ($4, $5, $6)",
        )
        .bind(staff.business.id)
        .bind(id)
        .bind(item.service_id)
        .bind(item.active)
        .bind(item.duration_minutes)
        .bind(item.price_minor)
        .bind(item.price_minor.map(|_| &policy.currency))
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "professional.services_replaced",
        "professional",
        id,
        json!({ "serviceIds": ids }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
