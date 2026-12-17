//! Public catalog and the bundle offer (who can do all of it, for how long).

use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiPath, ApiQuery},
    },
    modules::businesses::{self, Policy, BUFFER_MINUTES},
    shared::crypto,
};

pub const MAX_SERVICES: usize = 10;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PublicService {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub default_duration_minutes: Option<i32>,
    pub price_minor: Option<i64>,
    pub currency: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/public/services", tag = "public",
    operation_id = "listPublicServices",
    params(("slug" = String, Path)),
    responses((status = 200, body = Vec<PublicService>), (status = 404, body = ErrorBody)))]
pub async fn services(
    State(state): State<AppState>,
    ApiPath(slug): ApiPath<String>,
) -> Result<Json<Vec<PublicService>>, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let business = businesses::by_slug(&mut conn, &slug).await?;
    let services = sqlx::query_as(
        "SELECT id, name, description, default_duration_minutes,
                default_price_minor AS price_minor, currency::text AS currency
         FROM services WHERE business_id = $1 AND active ORDER BY name, id LIMIT 200",
    )
    .bind(business.id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(services))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceItem {
    pub service_id: Uuid,
    pub service_name: String,
    pub duration_minutes: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_minor: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OfferItem {
    pub item: ServiceItem,
    pub service_version: i32,
    pub assignment_version: i32,
}

/// What one professional offers for an ordered selection, from current rows only.
#[derive(Debug, Clone)]
pub struct Offer {
    pub professional_id: Uuid,
    pub professional_name: String,
    pub items: Vec<OfferItem>,
    pub total_minutes: i32,
    /// Present only when every item is priced in the same currency.
    pub total_price: Option<(i64, String)>,
}

impl Offer {
    pub fn service_items(&self) -> Vec<ServiceItem> {
        self.items.iter().map(|i| i.item.clone()).collect()
    }

    /// Opaque proof of the exact catalog snapshot the customer saw. Not a hold.
    pub fn fingerprint(&self, secret: &[u8], business_id: Uuid) -> Result<String, ApiError> {
        let mut canonical = format!("{business_id}|{}|{BUFFER_MINUTES}", self.professional_id);
        for i in &self.items {
            canonical.push_str(&format!(
                "|{}:{}:{}:{}:{:?}:{:?}",
                i.item.service_id,
                i.service_version,
                i.assignment_version,
                i.item.duration_minutes,
                i.item.price_minor,
                i.item.currency,
            ));
        }
        Ok(crypto::keyed_hash(secret, "quote-v1", &canonical)?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }
}

/// Ordered, distinct, 1 to 10, all active services of this business.
pub async fn check_services(
    conn: &mut PgConnection,
    business_id: Uuid,
    ids: &[Uuid],
) -> Result<(), ApiError> {
    let invalid = || ApiError::field("serviceIds", "invalid");
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if ids.is_empty() || ids.len() > MAX_SERVICES || sorted.len() != ids.len() {
        return Err(invalid());
    }
    let known: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM services WHERE business_id = $1 AND id = ANY($2) AND active",
    )
    .bind(business_id)
    .bind(ids)
    .fetch_one(conn)
    .await?;
    if known != ids.len() as i64 {
        return Err(invalid());
    }
    Ok(())
}

pub fn parse_service_ids(value: &str) -> Result<Vec<Uuid>, ApiError> {
    value
        .split(',')
        .take(MAX_SERVICES + 1)
        .map(|part| Uuid::parse_str(part.trim()))
        .collect::<Result<_, _>>()
        .map_err(|_| ApiError::field("serviceIds", "invalid"))
}

/// `None` unless the professional is active, offers every service and, when
/// `published_only` (public and customer paths), has a published profile.
/// Call [`check_services`] first.
pub async fn offer(
    conn: &mut PgConnection,
    policy: &Policy,
    professional_id: Uuid,
    service_ids: &[Uuid],
    published_only: bool,
) -> Result<Option<Offer>, ApiError> {
    let name: Option<String> = sqlx::query_scalar(
        "SELECT public_display_name FROM professionals
         WHERE business_id = $1 AND id = $2 AND active AND (public_profile_published OR NOT $3)",
    )
    .bind(policy.id)
    .bind(professional_id)
    .bind(published_only)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(professional_name) = name else {
        return Ok(None);
    };
    type Row = (Uuid, String, i32, Option<i64>, Option<String>, i32, i32);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.id, s.name, ps.duration_minutes,
                COALESCE(ps.price_minor, s.default_price_minor),
                COALESCE(ps.currency, s.currency)::text, s.version, ps.version
         FROM unnest($3::uuid[]) WITH ORDINALITY AS wanted(id, position)
         JOIN services s ON s.business_id = $1 AND s.id = wanted.id AND s.active
         JOIN professional_services ps ON ps.business_id = s.business_id
              AND ps.service_id = s.id AND ps.professional_id = $2 AND ps.active
         ORDER BY wanted.position",
    )
    .bind(policy.id)
    .bind(professional_id)
    .bind(service_ids)
    .fetch_all(conn)
    .await?;
    if rows.len() != service_ids.len() {
        return Ok(None);
    }
    let items: Vec<OfferItem> = rows
        .into_iter()
        .map(
            |(service_id, service_name, duration_minutes, price_minor, currency, sv, av)| {
                OfferItem {
                    item: ServiceItem {
                        service_id,
                        service_name,
                        duration_minutes,
                        price_minor,
                        currency,
                    },
                    service_version: sv,
                    assignment_version: av,
                }
            },
        )
        .collect();
    let total_minutes = items.iter().map(|i| i.item.duration_minutes).sum();
    let total_price = items
        .first()
        .and_then(|i| i.item.currency.clone())
        .and_then(|currency| {
            items
                .iter()
                .map(|i| {
                    i.item
                        .price_minor
                        .filter(|_| i.item.currency.as_ref() == Some(&currency))
                })
                .sum::<Option<i64>>()
                .map(|total| (total, currency.clone()))
        });
    Ok(Some(Offer {
        professional_id,
        professional_name,
        items,
        total_minutes,
        total_price,
    }))
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicProfessional {
    pub id: Uuid,
    pub display_name: String,
    pub bio: String,
    pub specialties: Vec<String>,
    pub photo_url: Option<String>,
    pub services: Vec<ServiceItem>,
    pub total_service_minutes: i32,
    pub buffer_minutes: i32,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase")]
pub struct ProfessionalsQuery {
    /// Ordered, comma-separated service IDs (1 to 10).
    pub service_ids: String,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/public/professionals", tag = "public",
    operation_id = "listPublicProfessionals",
    params(("slug" = String, Path), ProfessionalsQuery),
    responses((status = 200, body = Vec<PublicProfessional>), (status = 422, body = ErrorBody)))]
pub async fn professionals(
    State(state): State<AppState>,
    ApiPath(slug): ApiPath<String>,
    ApiQuery(query): ApiQuery<ProfessionalsQuery>,
) -> Result<Json<Vec<PublicProfessional>>, ApiError> {
    let ids = parse_service_ids(&query.service_ids)?;
    let mut conn = state.pool.acquire().await?;
    let business = businesses::by_slug(&mut conn, &slug).await?;
    let policy = businesses::policy(&mut conn, business.id).await?;
    check_services(&mut conn, business.id, &ids).await?;
    let rows: Vec<(Uuid, String, Option<Uuid>, Vec<String>)> = sqlx::query_as(
        "SELECT p.id, p.bio, p.photo_asset_id,
                ARRAY(SELECT s.name FROM professional_specialties ps
                      JOIN specialties s ON s.business_id = ps.business_id AND s.id = ps.specialty_id
                      WHERE ps.business_id = p.business_id AND ps.professional_id = p.id
                        AND ps.active AND s.active ORDER BY s.name)
         FROM professionals p
         WHERE p.business_id = $1 AND p.active AND p.public_profile_published
         ORDER BY p.public_display_name, p.id LIMIT 100",
    )
    .bind(business.id)
    .fetch_all(&mut *conn)
    .await?;
    let mut eligible = Vec::new();
    for (id, bio, photo, specialties) in rows {
        let Some(offer) = offer(&mut conn, &policy, id, &ids, true).await? else {
            continue;
        };
        eligible.push(PublicProfessional {
            id,
            bio,
            specialties,
            photo_url: photo.map(|asset| super::photo_url(&business.slug, id, asset)),
            services: offer.service_items(),
            total_service_minutes: offer.total_minutes,
            buffer_minutes: BUFFER_MINUTES as i32,
            display_name: offer.professional_name,
        });
    }
    Ok(Json(eligible))
}
