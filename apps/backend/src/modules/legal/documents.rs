//! Current published documents, choice validation and acceptance evidence.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    config::AppEnv, http::error::ApiError, modules::businesses::Business, shared::validate::Errors,
};

/// Leading text of every demo fixture. Production never serves or accepts these.
pub const DEMO_MARKER: &str = "# DEMO";

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub id: Uuid,
    pub kind: String,
    pub locale: String,
    pub version: i32,
    pub content: String,
    pub content_hash: String,
    pub effective_at: DateTime<Utc>,
}

/// Current effective published version of each kind. Never returns drafts.
/// In production, demo fixtures and businesses without operator identity yield nothing.
pub async fn current_documents(
    conn: &mut PgConnection,
    env: AppEnv,
    business: &Business,
    locale: &str,
) -> Result<Vec<Document>, ApiError> {
    let production = env == AppEnv::Production;
    if production && (business.legal_name.is_none() || business.contact_email.is_none()) {
        return Ok(Vec::new());
    }
    let mut documents: Vec<Document> = sqlx::query_as(
        "SELECT DISTINCT ON (kind) id, kind, locale, version, content, content_hash, effective_at
         FROM legal_documents
         WHERE business_id = $1 AND locale = $2 AND status = 'published' AND effective_at <= now()
         ORDER BY kind, version DESC",
    )
    .bind(business.id)
    .bind(locale)
    .fetch_all(conn)
    .await?;
    if production {
        documents.retain(|d| !d.content.starts_with(DEMO_MARKER));
    }
    Ok(documents)
}

/// Required acceptance choices. Each is a separate, explicit, unchecked-by-default action.
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegalChoices {
    pub terms_document_id: Uuid,
    pub privacy_document_id: Uuid,
    pub accept_terms: bool,
    pub acknowledge_privacy: bool,
    pub processing_consent: bool,
}

/// Optional and independent from the required choices and from the phone number.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WhatsappChoice {
    pub granted: bool,
    #[serde(default)]
    pub notice_document_id: Option<Uuid>,
}

/// Documents validated against the current versions, ready to record.
pub struct Accepted {
    terms: Document,
    privacy: Document,
    /// Present only when WhatsApp was granted.
    pub whatsapp_notice: Option<Uuid>,
}

/// Fails closed (`LEGAL_REQUIRED`) when required documents are not published.
pub async fn validate_choices(
    conn: &mut PgConnection,
    env: AppEnv,
    business: &Business,
    choices: &LegalChoices,
    whatsapp: Option<&WhatsappChoice>,
) -> Result<Accepted, ApiError> {
    let documents = current_documents(conn, env, business, &business.locale).await?;
    let find = |kind: &str| documents.iter().find(|d| d.kind == kind).cloned();
    let (Some(terms), Some(privacy)) = (find("terms"), find("privacy")) else {
        return Err(ApiError::LegalRequired);
    };
    let mut errors = Errors::default();
    if choices.terms_document_id != terms.id {
        errors.add("legal.termsDocumentId", "stale");
    }
    if choices.privacy_document_id != privacy.id {
        errors.add("legal.privacyDocumentId", "stale");
    }
    for (field, given) in [
        ("legal.acceptTerms", choices.accept_terms),
        ("legal.acknowledgePrivacy", choices.acknowledge_privacy),
        ("legal.processingConsent", choices.processing_consent),
    ] {
        if !given {
            errors.add(field, "required");
        }
    }
    let mut whatsapp_notice = None;
    if let Some(choice) = whatsapp.filter(|c| c.granted) {
        match find("whatsapp_notice") {
            Some(notice) if choice.notice_document_id == Some(notice.id) => {
                whatsapp_notice = Some(notice.id);
            }
            _ => errors.add("whatsappConsent.noticeDocumentId", "stale"),
        }
    }
    errors.finish()?;
    Ok(Accepted {
        terms,
        privacy,
        whatsapp_notice,
    })
}

pub async fn record_acceptances(
    conn: &mut PgConnection,
    business_id: Uuid,
    user_id: Uuid,
    accepted: &Accepted,
    source: &str,
) -> sqlx::Result<()> {
    for (document, action) in [
        (&accepted.terms, "acceptance"),
        (&accepted.privacy, "acknowledgement"),
        (&accepted.privacy, "required_processing_consent"),
    ] {
        sqlx::query(
            "INSERT INTO legal_acceptances
                 (business_id, user_id, document_id, document_hash, action, source)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (business_id, user_id, document_id, action) DO NOTHING",
        )
        .bind(business_id)
        .bind(user_id)
        .bind(document.id)
        .bind(&document.content_hash)
        .bind(action)
        .bind(source)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Gate for booking: the latest terms and privacy versions must both be accepted.
pub async fn require_current_acceptance(
    conn: &mut PgConnection,
    env: AppEnv,
    business: &Business,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let documents = current_documents(conn, env, business, &business.locale).await?;
    let required: Vec<Uuid> = documents
        .iter()
        .filter(|d| d.kind == "terms" || d.kind == "privacy")
        .map(|d| d.id)
        .collect();
    let accepted: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT document_id) FROM legal_acceptances
         WHERE business_id = $1 AND user_id = $2 AND document_id = ANY($3)",
    )
    .bind(business.id)
    .bind(user_id)
    .bind(&required)
    .fetch_one(conn)
    .await?;
    if required.len() != 2 || accepted != 2 {
        return Err(ApiError::LegalRequired);
    }
    Ok(())
}
