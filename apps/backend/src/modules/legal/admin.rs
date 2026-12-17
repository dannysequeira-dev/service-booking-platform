//! Owner-only drafting and publication. Published text never changes (database trigger).

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use super::DEMO_MARKER;
use crate::{
    app::AppState,
    config::AppEnv,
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

const COLUMNS: &str = "id, kind, locale, version, status, content, content_hash, effective_at, \
                       published_at, created_at";
const MAX_CONTENT: usize = 50_000;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AdminDocument {
    pub id: Uuid,
    pub kind: String,
    pub locale: String,
    pub version: i32,
    /// `draft`, `published` or `superseded`.
    pub status: String,
    pub content: String,
    pub content_hash: String,
    pub effective_at: Option<DateTime<Utc>>,
    pub published_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentDraft {
    /// `terms`, `privacy`, `cookies` or `whatsapp_notice`.
    kind: String,
    locale: String,
    /// Markdown.
    content: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentContent {
    content: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishRequest {
    /// Now when absent.
    effective_at: Option<DateTime<Utc>>,
}

fn hash(content: &str) -> String {
    Sha256::digest(content.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn check_content(errors: &mut Errors, content: &str) {
    if content.trim().is_empty() {
        errors.add("content", "required");
    } else if content.chars().count() > MAX_CONTENT {
        errors.add("content", "too_long");
    }
}

/// A `[bracketed]` field that is not a Markdown link still has to be filled in.
fn has_placeholder(content: &str) -> bool {
    content
        .split('[')
        .skip(1)
        .any(|rest| match rest.split_once(']') {
            Some((_, after)) => !after.starts_with('('),
            None => false,
        })
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/legal/documents", tag = "legal",
    operation_id = "listAdminLegalDocuments",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<AdminDocument>), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<AdminDocument>>, ApiError> {
    staff.require(perm::LEGAL_PUBLISH)?;
    let (limit, after) = query.parts()?;
    let items: Vec<AdminDocument> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM legal_documents
         WHERE business_id = $1 AND ($2::uuid IS NULL OR (created_at, id) <
               (SELECT created_at, id FROM legal_documents WHERE business_id = $1 AND id = $2))
         ORDER BY created_at DESC, id DESC LIMIT $3"
    ))
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |d| d.id)))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/legal/documents", tag = "legal",
    operation_id = "createLegalDocument", params(("slug" = String, Path)),
    request_body = DocumentDraft,
    responses((status = 201, body = AdminDocument), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn create(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<DocumentDraft>,
) -> Result<(StatusCode, Json<AdminDocument>), ApiError> {
    staff.require(perm::LEGAL_PUBLISH)?;
    let mut errors = Errors::default();
    if !["terms", "privacy", "cookies", "whatsapp_notice"].contains(&body.kind.as_str()) {
        errors.add("kind", "invalid");
    }
    let valid_locale = match body.locale.as_bytes() {
        [a, b] => a.is_ascii_lowercase() && b.is_ascii_lowercase(),
        [a, b, b'-', c, d] => {
            a.is_ascii_lowercase()
                && b.is_ascii_lowercase()
                && c.is_ascii_uppercase()
                && d.is_ascii_uppercase()
        }
        _ => false,
    };
    if !valid_locale {
        errors.add("locale", "invalid");
    }
    check_content(&mut errors, &body.content);
    errors.finish()?;
    let mut tx = state.pool.begin().await?;
    // Serializes version numbering.
    businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let document: AdminDocument = sqlx::query_as(&format!(
        "INSERT INTO legal_documents (business_id, kind, locale, version, content, content_hash)
         SELECT $1, $2, $3, COALESCE(max(version), 0) + 1, $4, $5 FROM legal_documents
         WHERE business_id = $1 AND kind = $2 AND locale = $3
         RETURNING {COLUMNS}"
    ))
    .bind(staff.business.id)
    .bind(&body.kind)
    .bind(&body.locale)
    .bind(&body.content)
    .bind(hash(&body.content))
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "legal.drafted",
        "legal_document",
        document.id,
        json!({ "kind": document.kind, "version": document.version }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(document)))
}

/// Locks a document that may still change.
async fn draft(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
) -> Result<AdminDocument, ApiError> {
    let document: AdminDocument = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM legal_documents WHERE business_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(business_id)
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::NotFound)?;
    if document.status != "draft" {
        return Err(ApiError::InvalidTransition);
    }
    Ok(document)
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/legal/documents/{id}", tag = "legal",
    operation_id = "updateLegalDraft", params(("slug" = String, Path), ("id" = Uuid, Path)),
    request_body = DocumentContent,
    responses((status = 200, body = AdminDocument), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<DocumentContent>,
) -> Result<Json<AdminDocument>, ApiError> {
    staff.require(perm::LEGAL_PUBLISH)?;
    let mut errors = Errors::default();
    check_content(&mut errors, &body.content);
    errors.finish()?;
    let mut tx = state.pool.begin().await?;
    draft(&mut tx, staff.business.id, id).await?;
    let document: AdminDocument = sqlx::query_as(&format!(
        "UPDATE legal_documents SET content = $3, content_hash = $4, updated_at = now()
         WHERE business_id = $1 AND id = $2 RETURNING {COLUMNS}"
    ))
    .bind(staff.business.id)
    .bind(id)
    .bind(&body.content)
    .bind(hash(&body.content))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(document))
}

/// Irreversible. New terms or privacy text blocks new bookings until accepted.
#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/legal/documents/{id}/publish", tag = "legal",
    operation_id = "publishLegalDocument",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = PublishRequest,
    responses((status = 200, body = AdminDocument), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn publish(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<PublishRequest>,
) -> Result<Json<AdminDocument>, ApiError> {
    staff.require(perm::LEGAL_PUBLISH)?;
    let mut tx = state.pool.begin().await?;
    // Serializes publications, so the version check below cannot be bypassed.
    businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let document = draft(&mut tx, staff.business.id, id).await?;
    let newer: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM legal_documents WHERE business_id = $1 AND kind = $2
             AND locale = $3 AND status <> 'draft' AND version > $4)",
    )
    .bind(staff.business.id)
    .bind(&document.kind)
    .bind(&document.locale)
    .bind(document.version)
    .fetch_one(&mut *tx)
    .await?;
    if newer {
        return Err(ApiError::InvalidTransition);
    }
    let mut errors = Errors::default();
    let now = Utc::now();
    if body
        .effective_at
        .is_some_and(|at| at < now - chrono::Duration::minutes(5))
    {
        errors.add("effectiveAt", "in_past");
    }
    if state.config.app_env == AppEnv::Production {
        let (name, email): (Option<String>, Option<String>) =
            sqlx::query_as("SELECT legal_name, contact_email FROM businesses WHERE id = $1")
                .bind(staff.business.id)
                .fetch_one(&mut *tx)
                .await?;
        if name.is_none() {
            errors.add("legalName", "required");
        }
        if email.is_none() {
            errors.add("contactEmail", "required");
        }
        if document.content.starts_with(DEMO_MARKER) || has_placeholder(&document.content) {
            errors.add("content", "placeholder");
        }
    }
    errors.finish()?;
    let effective_at = body.effective_at.filter(|at| *at > now);
    // With a future date the current text stays in force until then.
    if effective_at.is_none() {
        sqlx::query(
            "UPDATE legal_documents SET status = 'superseded', updated_at = now()
             WHERE business_id = $1 AND kind = $2 AND locale = $3 AND status = 'published'
                 AND effective_at <= now()",
        )
        .bind(staff.business.id)
        .bind(&document.kind)
        .bind(&document.locale)
        .execute(&mut *tx)
        .await?;
    }
    let published: AdminDocument = sqlx::query_as(&format!(
        "UPDATE legal_documents SET status = 'published', effective_at = COALESCE($3, now()),
                published_at = now(), published_by_user_id = $4, updated_at = now()
         WHERE business_id = $1 AND id = $2 RETURNING {COLUMNS}"
    ))
    .bind(staff.business.id)
    .bind(id)
    .bind(effective_at)
    .bind(staff.user_id)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "legal.published",
        "legal_document",
        id,
        json!({ "kind": published.kind, "version": published.version }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(published))
}

#[cfg(test)]
mod tests {
    #[test]
    fn unfilled_fields_are_detected_but_links_are_not() {
        assert!(super::has_placeholder("Operator: [legal name]."));
        assert!(!super::has_placeholder("See [privacy](/privacidad)."));
    }
}
