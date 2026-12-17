//! Published legal documents and versioned acceptance / consent evidence.

mod admin;
mod documents;

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi};

use super::{access::Customer, businesses};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
};

pub use documents::{
    current_documents, record_acceptances, require_current_acceptance, validate_choices, Accepted,
    Document, LegalChoices, WhatsappChoice, DEMO_MARKER,
};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/legal/documents", get(list))
        .route("/b/{slug}/me/legal/acceptances", post(accept))
        .route(
            "/b/{slug}/admin/legal/documents",
            get(admin::list).post(admin::create),
        )
        .route("/b/{slug}/admin/legal/documents/{id}", put(admin::update))
        .route(
            "/b/{slug}/admin/legal/documents/{id}/publish",
            post(admin::publish),
        )
}

#[derive(OpenApi)]
#[openapi(paths(
    list,
    accept,
    admin::list,
    admin::create,
    admin::update,
    admin::publish
))]
pub struct Api;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DocumentQuery {
    kind: Option<String>,
    locale: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/legal/documents", tag = "legal",
    operation_id = "listLegalDocuments",
    params(("slug" = String, Path), DocumentQuery),
    responses((status = 200, body = Vec<Document>), (status = 404, body = ErrorBody)))]
async fn list(
    State(state): State<AppState>,
    ApiPath(slug): ApiPath<String>,
    ApiQuery(query): ApiQuery<DocumentQuery>,
) -> Result<Json<Vec<Document>>, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let business = businesses::by_slug(&mut conn, &slug).await?;
    let locale = query.locale.as_deref().unwrap_or(&business.locale);
    let mut documents =
        current_documents(&mut conn, state.config.app_env, &business, locale).await?;
    if let Some(kind) = &query.kind {
        documents.retain(|d| &d.kind == kind);
    }
    Ok(Json(documents))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/me/legal/acceptances", tag = "legal",
    operation_id = "acceptLegalDocuments",
    params(("slug" = String, Path)), request_body = LegalChoices,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn accept(
    State(state): State<AppState>,
    customer: Customer,
    ApiJson(choices): ApiJson<LegalChoices>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool.begin().await?;
    let accepted = validate_choices(
        &mut tx,
        state.config.app_env,
        &customer.business,
        &choices,
        None,
    )
    .await?;
    record_acceptances(
        &mut tx,
        customer.business.id,
        customer.session.user_id,
        &accepted,
        "account",
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
