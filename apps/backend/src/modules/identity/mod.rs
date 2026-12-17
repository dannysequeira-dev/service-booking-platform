//! Registration, verification, sessions and password recovery.

pub mod accounts;
pub mod me;
mod oidc;
pub mod password;
pub mod sessions;

use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{AppendHeaders, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use super::{
    access::{self, CurrentSession, OptionalSession},
    businesses,
    clients::{self, Profile},
    legal::{self, LegalChoices, WhatsappChoice},
    notifications::{self, Email},
};
use crate::{
    app::AppState,
    http::{
        csrf,
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiQuery},
    },
    shared::{
        crypto, rate_limit,
        validate::{normalize_email, Address, Errors, PASSWORD_MAX, PASSWORD_MIN},
    },
};
use accounts::{Proof, Purpose};

const PREAUTH_MAX_AGE: u64 = 600;
const HOUR: i64 = 3600;
const QUARTER_HOUR: i64 = 900;
/// The window is shorter than the reset link lifetime, so a throttled address still has
/// a live link.
const MAILS_PER_QUARTER_HOUR: i32 = 3;

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/config", get(config))
        .route("/auth/me", get(current))
        .route("/auth/register", post(register))
        .route("/auth/verify-email", post(verify_email))
        .route("/auth/resend-verification", post(resend_verification))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/forgot-password", post(forgot_password))
        .route("/auth/reset-password", post(reset_password))
        .route("/auth/complete-onboarding", post(complete_onboarding))
        .route("/auth/accept-invite", post(access::invitations::accept))
        .route("/auth/oidc/{provider}/start", get(oidc::start))
        .route("/auth/oidc/{provider}/callback", get(oidc::callback))
        .route("/auth/oidc/{provider}/link", post(oidc::link))
}

#[derive(OpenApi)]
#[openapi(paths(
    config,
    current,
    register,
    verify_email,
    resend_verification,
    login,
    logout,
    forgot_password,
    reset_password,
    complete_onboarding,
    access::invitations::accept,
    oidc::start,
    oidc::callback,
    oidc::link
))]
pub struct Api;

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ConfigQuery {
    /// Accepted per contract; providers are deployment-wide.
    #[allow(dead_code)]
    business_slug: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct Providers {
    pub google: bool,
    pub microsoft: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthConfig {
    pub providers: Providers,
    pub csrf_token: String,
    pub password_min_length: usize,
    pub password_max_length: usize,
}

#[utoipa::path(get, path = "/api/v1/auth/config", tag = "auth", params(ConfigQuery),
    responses((status = 200, body = AuthConfig)))]
async fn config(
    State(state): State<AppState>,
    headers: HeaderMap,
    OptionalSession(session): OptionalSession,
    ApiQuery(_query): ApiQuery<ConfigQuery>,
) -> Result<Response, ApiError> {
    let mut cookies: Vec<HeaderValue> = Vec::new();
    let binding = match (session, csrf::cookie(&headers, csrf::SESSION_COOKIE)) {
        (Some(_), Some(token)) => token.to_owned(),
        (_, stale) => {
            // The CSRF guard prefers the session cookie, so a dead one must go.
            if stale.is_some() {
                cookies.push(csrf::set_cookie(csrf::SESSION_COOKIE, "", 0)?);
            }
            let preauth = csrf::cookie(&headers, csrf::PREAUTH_COOKIE)
                .map_or_else(crypto::random_token, str::to_owned);
            cookies.push(csrf::set_cookie(
                csrf::PREAUTH_COOKIE,
                &preauth,
                PREAUTH_MAX_AGE,
            )?);
            preauth
        }
    };
    let body = AuthConfig {
        providers: Providers {
            google: state.config.google_oidc.is_some(),
            microsoft: state.config.microsoft_oidc.is_some(),
        },
        csrf_token: csrf::token(state.config.session_secret.expose().as_bytes(), &binding)?,
        password_min_length: PASSWORD_MIN,
        password_max_length: PASSWORD_MAX,
    };
    let mut response = Json(body).into_response();
    for cookie in cookies {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(response)
}

#[utoipa::path(get, path = "/api/v1/auth/me", tag = "auth",
    responses((status = 200, body = me::Me), (status = 401, body = ErrorBody)))]
async fn current(
    State(state): State<AppState>,
    headers: HeaderMap,
    CurrentSession(session): CurrentSession,
) -> Result<Json<me::Me>, ApiError> {
    let token = csrf::cookie(&headers, csrf::SESSION_COOKIE).ok_or(ApiError::Unauthenticated)?;
    let csrf_token = csrf::token(state.config.session_secret.expose().as_bytes(), token)?;
    Ok(Json(me::load(&state, session, csrf_token).await?))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegisterRequest {
    given_names: String,
    family_names: String,
    email: String,
    password: String,
    whatsapp_phone: String,
    address: Address,
    business_slug: String,
    legal: LegalChoices,
    #[serde(default)]
    whatsapp_consent: WhatsappChoice,
}

/// Always 202 for a valid payload, whether or not the address already has an account.
#[utoipa::path(post, path = "/api/v1/auth/register", tag = "auth", request_body = RegisterRequest,
    responses((status = 202), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody),
              (status = 429, body = ErrorBody)))]
async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<RegisterRequest>,
) -> Result<StatusCode, ApiError> {
    rate_limit::check(
        &state,
        "register.ip",
        &rate_limit::client_ip(&headers),
        20,
        HOUR,
    )
    .await?;
    let mut errors = Errors::default();
    let email = errors.email("email", &body.email);
    errors.new_password("password", &body.password);
    let profile = Profile::validate(
        &mut errors,
        &body.given_names,
        &body.family_names,
        &body.whatsapp_phone,
        &body.address,
    );
    errors.finish()?;
    let normalized = normalize_email(&email);

    let mut conn = state.pool.acquire().await?;
    let business = businesses::by_slug(&mut conn, &body.business_slug).await?;
    let accepted = legal::validate_choices(
        &mut conn,
        state.config.app_env,
        &business,
        &body.legal,
        Some(&body.whatsapp_consent),
    )
    .await?;
    drop(conn);
    // Hashed for existing accounts too, so the response time does not tell them apart.
    let password_hash = password::hash(body.password).await?;
    // Per address throttling is silent: a 429 would let a stranger lock the address out.
    if !mail_allowed(&state, "register.email", &normalized).await? {
        return Ok(StatusCode::ACCEPTED);
    }

    let mut tx = state.pool.begin().await?;
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO users (email, email_normalized, display_name) VALUES ($1, $2, $3)
         ON CONFLICT (email_normalized) DO NOTHING RETURNING id",
    )
    .bind(&email)
    .bind(&normalized)
    .bind(profile.display_name())
    .fetch_optional(&mut *tx)
    .await?;
    let user_id = match created {
        Some(id) => Some(id),
        None => reclaim_unverified(&mut tx, &normalized, &profile.display_name()).await?,
    };
    match user_id {
        Some(user_id) => {
            accounts::set_password(&mut tx, user_id, &password_hash).await?;
            let client_id =
                clients::upsert_linked(&mut tx, business.id, user_id, &email, &profile).await?;
            legal::record_acceptances(&mut tx, business.id, user_id, &accepted, "registration")
                .await?;
            if let Some(notice) = accepted.whatsapp_notice {
                clients::set_whatsapp(
                    &mut tx,
                    business.id,
                    client_id,
                    user_id,
                    Some((notice, &profile.phone)),
                    "registration",
                )
                .await?;
            }
            accounts::issue_token(
                &mut tx,
                &state.config,
                user_id,
                &email,
                &normalized,
                Purpose::VerifyEmail,
            )
            .await?;
        }
        None => notify_existing(&mut tx, &state, &normalized).await?,
    }
    tx.commit().await?;
    Ok(StatusCode::ACCEPTED)
}

async fn mail_allowed(state: &AppState, scope: &str, email: &str) -> Result<bool, ApiError> {
    let (count, _) = rate_limit::hit(state, scope, email, QUARTER_HOUR).await?;
    Ok(count <= MAILS_PER_QUARTER_HOUR)
}

/// A never-verified account without staff ties has no proven owner: the latest
/// registration replaces its credentials; earlier links, sessions, consents and
/// acceptances die with them.
async fn reclaim_unverified(
    conn: &mut PgConnection,
    normalized: &str,
    display_name: &str,
) -> Result<Option<Uuid>, ApiError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE users u SET display_name = $2, updated_at = now()
         WHERE u.email_normalized = $1 AND u.email_verified_at IS NULL AND u.status = 'pending'
           AND u.anonymized_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id)
         RETURNING u.id",
    )
    .bind(normalized)
    .bind(display_name)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = id {
        sessions::revoke_user(conn, id).await?;
        accounts::discard_unproven(conn, id).await?;
        sqlx::query("DELETE FROM external_identities WHERE user_id = $1")
            .bind(id)
            .execute(conn)
            .await?;
    }
    Ok(id)
}

/// Tells the mailbox owner, at most once an hour, without changing anything.
async fn notify_existing(
    conn: &mut PgConnection,
    state: &AppState,
    normalized: &str,
) -> Result<(), ApiError> {
    let existing: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, email FROM users
         WHERE email_normalized = $1 AND status <> 'suspended' AND anonymized_at IS NULL",
    )
    .bind(normalized)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((user_id, email)) = existing {
        let hour = chrono::Utc::now().timestamp() / HOUR;
        notifications::enqueue_email(
            conn,
            &state.config,
            Email {
                event_type: notifications::ACCOUNT_EXISTS,
                business_id: None,
                user_id: Some(user_id),
                recipient: &email,
                payload: json!({}),
                dedupe_key: format!("account_exists:{user_id}:{hour}"),
                secret: None,
            },
        )
        .await?;
    }
    Ok(())
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyEmailRequest {
    token: String,
    /// Required unless the request carries a session of the same account.
    #[serde(default)]
    password: Option<String>,
}

/// The link proves the mailbox only. Activation also needs proof of the credentials,
/// or whoever registered the address first would get an active account.
#[utoipa::path(post, path = "/api/v1/auth/verify-email", tag = "auth",
    request_body = VerifyEmailRequest,
    responses((status = 204), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
async fn verify_email(
    State(state): State<AppState>,
    headers: HeaderMap,
    OptionalSession(session): OptionalSession,
    ApiJson(body): ApiJson<VerifyEmailRequest>,
) -> Result<StatusCode, ApiError> {
    let ip = rate_limit::client_ip(&headers);
    rate_limit::check(&state, "token.ip", &ip, 30, QUARTER_HOUR).await?;
    let mut conn = state.pool.acquire().await?;
    let user_id = accounts::token_owner(&mut conn, &body.token, Purpose::VerifyEmail).await?;
    let keep_session = session
        .filter(|s| s.user_id == user_id)
        .map(|s| s.session_id);
    if keep_session.is_none() {
        let password = body
            .password
            .ok_or_else(|| ApiError::field("password", "required"))?;
        let subject = user_id.to_string();
        rate_limit::check(&state, "verify.password", &subject, 10, QUARTER_HOUR).await?;
        let stored: Option<String> =
            sqlx::query_scalar("SELECT password_hash FROM password_credentials WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&mut *conn)
                .await?;
        if password.chars().count() > PASSWORD_MAX || !password::verify(password, stored).await? {
            return Err(ApiError::field("password", "invalid"));
        }
    }
    drop(conn);
    // A concurrent re-registration revokes the token, so consuming it rechecks the proof.
    let mut tx = state.pool.begin().await?;
    let user_id = accounts::consume_token(&mut tx, &body.token, Purpose::VerifyEmail).await?;
    let proof = Proof::Registrant { keep_session };
    accounts::activate(&mut tx, &state.config, user_id, proof).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EmailRequest {
    email: String,
}

/// Shared shape of resend and forgot: always the generic 202. Past the per-address
/// limit nothing is minted or revoked, so the last mailed link keeps working.
async fn mail_token(
    state: &AppState,
    headers: &HeaderMap,
    email: &str,
    purpose: Purpose,
) -> Result<StatusCode, ApiError> {
    let (ip_scope, email_scope) = match purpose {
        Purpose::VerifyEmail => ("resend.ip", "resend.email"),
        Purpose::ResetPassword => ("forgot.ip", "forgot.email"),
    };
    rate_limit::check(state, ip_scope, &rate_limit::client_ip(headers), 20, HOUR).await?;
    let normalized = normalize_email(email);
    if !mail_allowed(state, email_scope, &normalized).await? {
        return Ok(StatusCode::ACCEPTED);
    }
    let mut tx = state.pool.begin().await?;
    let user: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, email FROM users
         WHERE email_normalized = $1 AND status <> 'suspended' AND anonymized_at IS NULL
           AND ($2 OR email_verified_at IS NULL)
         FOR UPDATE",
    )
    .bind(&normalized)
    .bind(matches!(purpose, Purpose::ResetPassword))
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((user_id, email)) = user {
        accounts::issue_token(
            &mut tx,
            &state.config,
            user_id,
            &email,
            &normalized,
            purpose,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(post, path = "/api/v1/auth/resend-verification", tag = "auth",
    request_body = EmailRequest, responses((status = 202), (status = 429, body = ErrorBody)))]
async fn resend_verification(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<EmailRequest>,
) -> Result<StatusCode, ApiError> {
    mail_token(&state, &headers, &body.email, Purpose::VerifyEmail).await
}

#[utoipa::path(post, path = "/api/v1/auth/forgot-password", tag = "auth",
    request_body = EmailRequest, responses((status = 202), (status = 429, body = ErrorBody)))]
async fn forgot_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<EmailRequest>,
) -> Result<StatusCode, ApiError> {
    mail_token(&state, &headers, &body.email, Purpose::ResetPassword).await
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    email: String,
    password: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    /// False means a limited session: verify before using the account.
    pub email_verified: bool,
    pub csrf_token: String,
}

#[utoipa::path(post, path = "/api/v1/auth/login", tag = "auth", request_body = LoginRequest,
    responses((status = 200, body = LoginResponse), (status = 401, body = ErrorBody),
              (status = 429, body = ErrorBody)))]
async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<LoginRequest>,
) -> Result<Response, ApiError> {
    let ip = rate_limit::client_ip(&headers);
    let normalized = normalize_email(&body.email);
    rate_limit::check(&state, "login.ip", &ip, 50, QUARTER_HOUR).await?;
    // Per address and source, so a stranger cannot lock the owner out from elsewhere.
    let pair = format!("{ip} {normalized}");
    rate_limit::check(&state, "login.pair", &pair, 10, QUARTER_HOUR).await?;
    // Across sources an address is only slowed down, never locked out.
    let (attempts, _) = rate_limit::hit(&state, "login.email", &normalized, QUARTER_HOUR).await?;
    let excess = u64::try_from(attempts - 20).unwrap_or(0).min(20);
    tokio::time::sleep(std::time::Duration::from_millis(excess * 100)).await;
    if body.password.chars().count() > PASSWORD_MAX {
        return Err(ApiError::Unauthenticated);
    }
    let account: Option<(Uuid, bool, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.email_verified_at IS NOT NULL, p.password_hash
         FROM users u LEFT JOIN password_credentials p ON p.user_id = u.id
         WHERE u.email_normalized = $1 AND u.status <> 'suspended' AND u.anonymized_at IS NULL",
    )
    .bind(&normalized)
    .fetch_optional(&state.pool)
    .await?;
    let stored = account.as_ref().and_then(|a| a.2.clone());
    let valid = password::verify(body.password, stored).await?;
    let Some((user_id, email_verified, _)) = account.filter(|_| valid) else {
        return Err(ApiError::Unauthenticated);
    };
    // Rotate: whatever session this browser had ends here.
    if let Some(previous) = csrf::cookie(&headers, csrf::SESSION_COOKIE) {
        sessions::revoke_token(&state.pool, previous).await?;
    }
    let mut conn = state.pool.acquire().await?;
    let session = sessions::create(&mut conn, &state, user_id).await?;
    let max_age = state.config.session_absolute_hours * 3600;
    let cookies = AppendHeaders([
        (
            header::SET_COOKIE,
            csrf::set_cookie(csrf::SESSION_COOKIE, &session.token, max_age)?,
        ),
        (
            header::SET_COOKIE,
            csrf::set_cookie(csrf::PREAUTH_COOKIE, "", 0)?,
        ),
    ]);
    let body = LoginResponse {
        email_verified,
        csrf_token: session.csrf_token,
    };
    Ok((cookies, Json(body)).into_response())
}

#[utoipa::path(post, path = "/api/v1/auth/logout", tag = "auth", responses((status = 204)))]
async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    if let Some(token) = csrf::cookie(&headers, csrf::SESSION_COOKIE) {
        sessions::revoke_token(&state.pool, token).await?;
    }
    let cookie = csrf::set_cookie(csrf::SESSION_COOKIE, "", 0)?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResetRequest {
    token: String,
    new_password: String,
}

#[utoipa::path(post, path = "/api/v1/auth/reset-password", tag = "auth",
    request_body = ResetRequest,
    responses((status = 204), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
async fn reset_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<ResetRequest>,
) -> Result<StatusCode, ApiError> {
    let ip = rate_limit::client_ip(&headers);
    rate_limit::check(&state, "token.ip", &ip, 30, QUARTER_HOUR).await?;
    let mut errors = Errors::default();
    errors.new_password("newPassword", &body.new_password);
    errors.finish()?;
    let password_hash = password::hash(body.new_password).await?;
    let mut tx = state.pool.begin().await?;
    let user_id = accounts::consume_token(&mut tx, &body.token, Purpose::ResetPassword).await?;
    accounts::set_password(&mut tx, user_id, &password_hash).await?;
    // Reaching the mailbox also proves it.
    accounts::activate(&mut tx, &state.config, user_id, Proof::Mailbox).await?;
    sessions::revoke_user(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OnboardingRequest {
    given_names: String,
    family_names: String,
    /// Must equal the account address; changing it is a separate verified flow.
    email: String,
    whatsapp_phone: String,
    address: Address,
    business_slug: String,
    legal: LegalChoices,
    #[serde(default)]
    whatsapp_consent: WhatsappChoice,
}

#[utoipa::path(post, path = "/api/v1/auth/complete-onboarding", tag = "auth",
    request_body = OnboardingRequest,
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn complete_onboarding(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
    ApiJson(body): ApiJson<OnboardingRequest>,
) -> Result<StatusCode, ApiError> {
    let subject = session.user_id.to_string();
    rate_limit::check(&state, "onboarding", &subject, 10, HOUR).await?;
    let mut tx = state.pool.begin().await?;
    let (email, stored_key): (String, String) =
        sqlx::query_as("SELECT email, email_normalized FROM users WHERE id = $1 FOR UPDATE")
            .bind(session.user_id)
            .fetch_one(&mut *tx)
            .await?;
    // From the address, not the stored key: a shadow account (see `oidc`) must answer
    // like any other here.
    let normalized = normalize_email(&email);
    let shadow = oidc::is_shadow(&stored_key);
    let mut errors = Errors::default();
    if normalize_email(&body.email) != normalized {
        errors.add("email", "mismatch");
    }
    let profile = Profile::validate(
        &mut errors,
        &body.given_names,
        &body.family_names,
        &body.whatsapp_phone,
        &body.address,
    );
    errors.finish()?;
    let business = businesses::by_slug(&mut tx, &body.business_slug).await?;
    let accepted = legal::validate_choices(
        &mut tx,
        state.config.app_env,
        &business,
        &body.legal,
        Some(&body.whatsapp_consent),
    )
    .await?;
    // A complete profile is edited through PATCH me/profile, which handles phone changes.
    let complete: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM clients WHERE business_id = $1 AND linked_user_id = $2
                        AND profile_completed_at IS NOT NULL)",
    )
    .bind(business.id)
    .bind(session.user_id)
    .fetch_one(&mut *tx)
    .await?;
    if !complete {
        let client_id =
            clients::upsert_linked(&mut tx, business.id, session.user_id, &email, &profile).await?;
        // A shadow carries someone else's address: staff must not see it as a live client.
        if shadow {
            sqlx::query(
                "UPDATE clients SET status = 'archived' WHERE business_id = $1 AND id = $2",
            )
            .bind(business.id)
            .bind(client_id)
            .execute(&mut *tx)
            .await?;
        }
        if let Some(notice) = accepted.whatsapp_notice {
            clients::set_whatsapp(
                &mut tx,
                business.id,
                client_id,
                session.user_id,
                Some((notice, &profile.phone)),
                "onboarding",
            )
            .await?;
        }
        sqlx::query("UPDATE users SET display_name = $2, updated_at = now() WHERE id = $1")
            .bind(session.user_id)
            .bind(profile.display_name())
            .execute(&mut *tx)
            .await?;
    }
    legal::record_acceptances(
        &mut tx,
        business.id,
        session.user_id,
        &accepted,
        "onboarding",
    )
    .await?;
    // Never for a shadow (the mail would reach the real owner and could not be used), and
    // within the same per-address budget as registration.
    if !session.email_verified
        && !shadow
        && !accounts::has_live_token(&mut tx, session.user_id, Purpose::VerifyEmail).await?
        && mail_allowed(&state, "register.email", &normalized).await?
    {
        accounts::issue_token(
            &mut tx,
            &state.config,
            session.user_id,
            &email,
            &normalized,
            Purpose::VerifyEmail,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
