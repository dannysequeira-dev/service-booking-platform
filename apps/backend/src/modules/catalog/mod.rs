//! Dynamic services, professionals, specialties, assignments and public media.

pub mod media;
mod professionals;
pub mod public;
mod services;

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, patch, post, put},
    Router,
};
use chrono::Utc;
use sqlx::PgConnection;
use utoipa::OpenApi;
use uuid::Uuid;

use super::access::Staff;
use crate::{app::AppState, http::error::ApiError};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/b/{slug}/admin/services",
            get(services::list).post(services::create),
        )
        .route("/b/{slug}/admin/services/{id}", patch(services::update))
        .route(
            "/b/{slug}/admin/services/{id}/deactivate",
            post(services::deactivate),
        )
        .route(
            "/b/{slug}/admin/specialties",
            get(services::list_specialties).post(services::create_specialty),
        )
        .route(
            "/b/{slug}/admin/specialties/{id}",
            patch(services::update_specialty),
        )
        .route(
            "/b/{slug}/admin/professionals",
            get(professionals::list).post(professionals::create),
        )
        .route(
            "/b/{slug}/admin/professionals/{id}",
            patch(professionals::update),
        )
        .route(
            "/b/{slug}/admin/professionals/{id}/deactivate",
            post(professionals::deactivate),
        )
        .route(
            "/b/{slug}/admin/professionals/{id}/specialties",
            put(professionals::set_specialties),
        )
        .route(
            "/b/{slug}/admin/professionals/{id}/services",
            put(professionals::set_services),
        )
        .route(
            "/b/{slug}/admin/professionals/{id}/photo",
            post(media::upload)
                .delete(media::remove)
                .layer(DefaultBodyLimit::max(media::BODY_LIMIT)),
        )
        .route("/b/{slug}/public/services", get(public::services))
        .route("/b/{slug}/public/professionals", get(public::professionals))
        .route(
            "/b/{slug}/public/professionals/{id}/photo/{assetId}",
            get(media::serve),
        )
}

#[derive(OpenApi)]
#[openapi(paths(
    services::list,
    services::create,
    services::update,
    services::deactivate,
    services::list_specialties,
    services::create_specialty,
    services::update_specialty,
    professionals::list,
    professionals::create,
    professionals::update,
    professionals::deactivate,
    professionals::set_specialties,
    professionals::set_services,
    media::upload,
    media::remove,
    media::serve,
    public::services,
    public::professionals
))]
pub struct Api;

fn photo_url(slug: &str, professional_id: Uuid, asset_id: Uuid) -> String {
    format!("/api/v1/b/{slug}/public/professionals/{professional_id}/photo/{asset_id}")
}

/// Rejects a change while future confirmed bookings depend on it.
async fn reject_booked(
    conn: &mut PgConnection,
    staff: &Staff,
    professional_id: Option<Uuid>,
    service_ids: Option<&[Uuid]>,
) -> Result<(), ApiError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.id FROM appointments a
         WHERE a.business_id = $1 AND a.status = 'confirmed' AND a.blocked_end_at > $2
           AND ($3::uuid IS NULL OR a.professional_id = $3)
           AND ($4::uuid[] IS NULL OR EXISTS (SELECT 1 FROM appointment_items i
                WHERE i.business_id = a.business_id AND i.appointment_id = a.id
                  AND i.service_id = ANY($4)))
         ORDER BY a.start_at, a.id",
    )
    .bind(staff.business.id)
    .bind(Utc::now())
    .bind(professional_id)
    .bind(service_ids)
    .fetch_all(conn)
    .await?;
    if ids.is_empty() {
        Ok(())
    } else {
        Err(super::scheduling::conflict(staff, professional_id, ids))
    }
}
