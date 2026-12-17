use axum::{
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::middleware::current_request_id;

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Debug, Clone, Serialize, ToSchema, PartialEq, Eq)]
pub struct FieldError {
    /// camelCase request field name.
    pub field: String,
    /// Stable machine code, e.g. `required`, `too_long`, `invalid`.
    pub code: String,
}

impl FieldError {
    pub fn new(field: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            code: code.into(),
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDetail {
    pub code: String,
    pub message: String,
    pub request_id: Uuid,
    pub field_errors: Vec<FieldError>,
    /// Only for authorized staff on SCHEDULE_CONFLICT.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub appointment_ids: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("malformed request")]
    BadRequest,
    #[error("validation failed")]
    Validation(Vec<FieldError>),
    #[error("request body too large")]
    PayloadTooLarge,
    #[error("method not allowed")]
    MethodNotAllowed,
    #[error("unauthenticated")]
    Unauthenticated,
    #[error("email unverified")]
    EmailUnverified,
    #[error("profile incomplete")]
    ProfileIncomplete,
    #[error("legal acceptance required")]
    LegalRequired,
    #[error("forbidden")]
    Forbidden,
    #[error("not found")]
    NotFound,
    #[error("slot unavailable")]
    SlotUnavailable,
    #[error("quote changed")]
    QuoteChanged,
    #[error("version conflict")]
    VersionConflict,
    #[error("idempotency conflict")]
    IdempotencyConflict,
    /// Pass IDs only when the caller is authorized staff.
    #[error("schedule conflict")]
    ScheduleConflict(Vec<Uuid>),
    #[error("invalid transition")]
    InvalidTransition,
    #[error("rate limited")]
    RateLimited { retry_after_secs: u64 },
    #[error("provider disabled")]
    ProviderDisabled,
    #[error("request timed out")]
    Timeout,
    /// The chain is logged: never put PII, tokens or payloads in it.
    #[error("internal error")]
    Internal(#[from] anyhow::Error),
}

impl ApiError {
    pub fn field(field: &str, code: &str) -> Self {
        Self::Validation(vec![FieldError::new(field, code)])
    }

    pub fn status_and_code(&self) -> (StatusCode, &'static str) {
        use StatusCode as S;
        match self {
            Self::BadRequest => (S::BAD_REQUEST, "VALIDATION_ERROR"),
            Self::Validation(_) => (S::UNPROCESSABLE_ENTITY, "VALIDATION_ERROR"),
            Self::PayloadTooLarge => (S::PAYLOAD_TOO_LARGE, "VALIDATION_ERROR"),
            Self::MethodNotAllowed => (S::METHOD_NOT_ALLOWED, "VALIDATION_ERROR"),
            Self::Unauthenticated => (S::UNAUTHORIZED, "UNAUTHENTICATED"),
            Self::EmailUnverified => (S::FORBIDDEN, "EMAIL_UNVERIFIED"),
            Self::ProfileIncomplete => (S::FORBIDDEN, "PROFILE_INCOMPLETE"),
            Self::LegalRequired => (S::FORBIDDEN, "LEGAL_REQUIRED"),
            Self::Forbidden => (S::FORBIDDEN, "FORBIDDEN"),
            Self::NotFound => (S::NOT_FOUND, "NOT_FOUND"),
            Self::SlotUnavailable => (S::CONFLICT, "SLOT_UNAVAILABLE"),
            Self::QuoteChanged => (S::CONFLICT, "QUOTE_CHANGED"),
            Self::VersionConflict => (S::CONFLICT, "VERSION_CONFLICT"),
            Self::IdempotencyConflict => (S::CONFLICT, "IDEMPOTENCY_CONFLICT"),
            Self::ScheduleConflict(_) => (S::CONFLICT, "SCHEDULE_CONFLICT"),
            Self::InvalidTransition => (S::CONFLICT, "INVALID_TRANSITION"),
            Self::RateLimited { .. } => (S::TOO_MANY_REQUESTS, "RATE_LIMITED"),
            Self::ProviderDisabled => (S::SERVICE_UNAVAILABLE, "PROVIDER_DISABLED"),
            Self::Timeout => (S::SERVICE_UNAVAILABLE, "INTERNAL_ERROR"),
            Self::Internal(_) => (S::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR"),
        }
    }

    fn message(&self) -> &'static str {
        match self {
            Self::BadRequest => "The request could not be read.",
            Self::Validation(_) => "Some fields are invalid.",
            Self::PayloadTooLarge => "The request is too large.",
            Self::MethodNotAllowed => "Method not allowed.",
            Self::Unauthenticated => "Sign in to continue.",
            Self::EmailUnverified => "Verify your email to continue.",
            Self::ProfileIncomplete => "Complete your profile to continue.",
            Self::LegalRequired => "Accept the current policies to continue.",
            Self::Forbidden => "You are not allowed to do this.",
            Self::NotFound => "Not found.",
            Self::SlotUnavailable => "Selected time is no longer available.",
            Self::QuoteChanged => "The quote changed. Review it again.",
            Self::VersionConflict => "This record changed. Reload and retry.",
            Self::IdempotencyConflict => "Idempotency key reused with a different request.",
            Self::ScheduleConflict(_) => "The change conflicts with existing appointments.",
            Self::InvalidTransition => "This action is not allowed in the current state.",
            Self::RateLimited { .. } => "Too many requests. Try again later.",
            Self::ProviderDisabled => "This feature is not available.",
            Self::Timeout => "The request took too long.",
            Self::Internal(_) => "Unexpected error.",
        }
    }
}

/// `23P01` (exclusion violation) is the booking collision guard. Other database
/// errors keep only SQLSTATE and constraint name: messages may contain row data.
impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        let cause = match error {
            sqlx::Error::RowNotFound => return Self::NotFound,
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23P01") => {
                return Self::SlotUnavailable
            }
            sqlx::Error::Database(db) => format!(
                "database error code={} constraint={}",
                db.code().as_deref().unwrap_or("unknown"),
                db.constraint().unwrap_or("none")
            ),
            sqlx::Error::PoolTimedOut => "database pool timeout".to_owned(),
            sqlx::Error::Io(_) => "database I/O error".to_owned(),
            _ => "database client error".to_owned(),
        };
        Self::Internal(anyhow::Error::msg(cause))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = self.status_and_code();
        let request_id = current_request_id();
        if let Self::Internal(cause) = &self {
            tracing::error!(%request_id, cause = %format!("{cause:#}"), "internal error");
        }
        let message = self.message().to_owned();
        let (mut field_errors, mut appointment_ids, mut retry_after) = Default::default();
        match self {
            Self::Validation(fields) => field_errors = fields,
            Self::ScheduleConflict(ids) => appointment_ids = ids,
            Self::RateLimited { retry_after_secs } => retry_after = Some(retry_after_secs),
            _ => {}
        }
        let body = ErrorBody {
            error: ErrorDetail {
                code: code.to_owned(),
                message,
                request_id,
                field_errors,
                appointment_ids,
            },
        };
        let mut response = (status, Json(body)).into_response();
        let retry_after: Option<u64> = retry_after;
        if let Some(seconds) = retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn render(error: ApiError) -> (StatusCode, serde_json::Value) {
        let response = error.into_response();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn renders_contract_shape() {
        let (status, body) = render(ApiError::field("email", "required")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "VALIDATION_ERROR");
        assert_eq!(body["error"]["fieldErrors"][0]["field"], "email");
        assert!(body["error"]["requestId"].is_string());
        assert!(body["error"].get("appointmentIds").is_none());
    }

    #[tokio::test]
    async fn internal_errors_do_not_leak_the_cause() {
        let (status, body) = render(anyhow::anyhow!("secret detail").into()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!body.to_string().contains("secret detail"));
    }

    #[test]
    fn maps_statuses_and_sqlx_errors() {
        let status = |e: ApiError| e.status_and_code();
        assert_eq!(
            status(sqlx::Error::RowNotFound.into()),
            (StatusCode::NOT_FOUND, "NOT_FOUND")
        );
        assert_eq!(status(sqlx::Error::PoolTimedOut.into()).1, "INTERNAL_ERROR");
        assert_eq!(status(ApiError::LegalRequired).0, StatusCode::FORBIDDEN);
        assert_eq!(status(ApiError::QuoteChanged).0, StatusCode::CONFLICT);
    }

    #[test]
    fn rate_limit_sets_retry_after() {
        let response = ApiError::RateLimited {
            retry_after_secs: 30,
        }
        .into_response();
        assert_eq!(response.headers()[header::RETRY_AFTER], "30");
    }
}
