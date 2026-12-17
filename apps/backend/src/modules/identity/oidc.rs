//! Sign-in with Google or Microsoft: authorization code with PKCE, one-use state and
//! nonce bound to the browser. A matching email never links or opens an account.
//!
//! When the provider does not assert the address (Microsoft) and it already belongs
//! to a proven account, the visitor gets a shadow account that can never be
//! verified, so the outcome looks exactly like a new sign-up and reveals nothing.

use std::time::Duration;

use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use url::Url;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{password, sessions};
use crate::{
    app::AppState,
    config::OidcConfig,
    http::{
        csrf,
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    modules::access::{OptionalSession, VerifiedUser},
    shared::{
        crypto, rate_limit,
        validate::{normalize_email, Errors, PASSWORD_MAX},
    },
};

const FLOW_COOKIE: &str = "__Host-auth-flow";
const FLOW_SECONDS: u64 = 600;
/// Placeholder key of a shadow account; not an address, so it never matches one.
const SHADOW_PREFIX: &str = "shadow:";

/// Whether a stored account key belongs to a shadow of an already proven address.
pub(super) fn is_shadow(email_normalized: &str) -> bool {
    email_normalized.starts_with(SHADOW_PREFIX)
}
/// Tenant of personal Microsoft accounts.
const CONSUMER_TENANT: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Provider {
    Google,
    Microsoft,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
        }
    }

    /// Unknown provider is `NOT_FOUND`; a disabled one is `PROVIDER_DISABLED`.
    fn parse<'a>(state: &'a AppState, name: &str) -> Result<(Self, &'a OidcConfig), ApiError> {
        let (provider, config) = match name {
            "google" => (Self::Google, &state.config.google_oidc),
            "microsoft" => (Self::Microsoft, &state.config.microsoft_oidc),
            _ => return Err(ApiError::NotFound),
        };
        let config = config.as_ref().ok_or(ApiError::ProviderDisabled)?;
        Ok((provider, config))
    }
}

/// Fixed destinations: the caller only names one.
fn destination(key: &str) -> &'static str {
    match key {
        "booking" => "reservar",
        "admin" => "admin",
        "profile" => "cuenta/perfil",
        _ => "cuenta/citas",
    }
}

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
}

fn http() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

async fn discover(provider: Provider, config: &OidcConfig) -> anyhow::Result<Discovery> {
    let url = format!("{}/.well-known/openid-configuration", config.issuer);
    let found: Discovery = http()?
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    // Microsoft's multi-tenant documents name a tenant template on the same host.
    let issuer_ok = match provider {
        Provider::Google => found.issuer == config.issuer,
        Provider::Microsoft => {
            let host = |v: &str| Url::parse(v).ok().map(|u| u.origin().ascii_serialization());
            host(&found.issuer) == host(&config.issuer) && found.issuer.ends_with("/v2.0")
        }
    };
    anyhow::ensure!(issuer_ok, "discovery issuer mismatch");
    for endpoint in [
        &found.authorization_endpoint,
        &found.token_endpoint,
        &found.jwks_uri,
    ] {
        anyhow::ensure!(
            config.mock || endpoint.starts_with("https://"),
            "discovery endpoint is not https"
        );
    }
    Ok(found)
}

fn redirect_uri(state: &AppState, provider: Provider) -> String {
    format!(
        "{}api/v1/auth/oidc/{}/callback",
        state.config.public_base_url,
        provider.name()
    )
}

/// Stores the one-use transaction; returns the provider URL and the flow cookie.
async fn begin(
    state: &AppState,
    headers: &HeaderMap,
    (provider, config): (Provider, &OidcConfig),
    return_key: &str,
    linking: Option<Uuid>,
) -> Result<(String, HeaderValue), ApiError> {
    let ip = rate_limit::client_ip(headers);
    rate_limit::check(state, "oidc.start", &ip, 30, 900).await?;
    let discovery = discover(provider, config)
        .await
        .map_err(|_| ApiError::ProviderDisabled)?;
    let binding =
        csrf::cookie(headers, FLOW_COOKIE).map_or_else(crypto::random_token, str::to_owned);
    let (csrf_state, nonce, verifier) = (
        crypto::random_token(),
        crypto::random_token(),
        crypto::random_token(),
    );
    let state_hash = crypto::hash(&csrf_state);
    let context = URL_SAFE_NO_PAD.encode(&state_hash);
    // Stored as nonce followed by ciphertext.
    let (sealed, mut stored) =
        crypto::seal(&state.config.job_encryption_key(), &context, &verifier)?;
    stored.extend(sealed);
    sqlx::query(
        "INSERT INTO oidc_transactions (state_hash, nonce, pkce_verifier_enc, provider,
             browser_binding_hash, return_key, linking_user_id, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() + make_interval(secs => $8))",
    )
    .bind(state_hash)
    .bind(&nonce)
    .bind(stored)
    .bind(provider.name())
    .bind(crypto::hash(&binding))
    .bind(return_key)
    .bind(linking)
    .bind(FLOW_SECONDS as f64)
    .execute(&state.pool)
    .await?;
    let mut url =
        Url::parse(&discovery.authorization_endpoint).map_err(|_| ApiError::ProviderDisabled)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &config.client_id)
        .append_pair("redirect_uri", &redirect_uri(state, provider))
        .append_pair("scope", "openid email profile")
        .append_pair("state", &csrf_state)
        .append_pair("nonce", &nonce)
        .append_pair(
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(crypto::hash(&verifier)),
        )
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    let cookie = csrf::set_cookie(FLOW_COOKIE, &binding, FLOW_SECONDS)?;
    Ok((url.into(), cookie))
}

fn redirect(location: &str, cookies: Vec<HeaderValue>) -> Result<Response, ApiError> {
    let location = HeaderValue::from_str(location)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("invalid redirect")))?;
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, location)]).into_response();
    for cookie in cookies {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(response)
}

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct StartQuery {
    /// `booking`, `profile`, `admin` or `appointments` (default).
    return_to: Option<String>,
}

/// Full-page navigation to the provider.
#[utoipa::path(get, path = "/api/v1/auth/oidc/{provider}/start", tag = "auth",
    operation_id = "startOidcLogin", params(("provider" = String, Path), StartQuery),
    responses((status = 303), (status = 404, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn start(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiPath(provider): ApiPath<String>,
    ApiQuery(query): ApiQuery<StartQuery>,
) -> Result<Response, ApiError> {
    let provider = Provider::parse(&state, &provider)?;
    let return_key = query
        .return_to
        .as_deref()
        .filter(|key| ["booking", "profile", "admin"].contains(key))
        .unwrap_or("appointments");
    let (url, cookie) = begin(&state, &headers, provider, return_key, None).await?;
    redirect(&url, vec![cookie])
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkRequest {
    /// Current password. Accounts without one must have signed in recently.
    password: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LinkResponse {
    /// Navigate the browser here.
    pub authorization_url: String,
}

/// Linking is an explicit act of a signed-in, verified account that proves itself again.
#[utoipa::path(post, path = "/api/v1/auth/oidc/{provider}/link", tag = "auth",
    operation_id = "linkOidcProvider", params(("provider" = String, Path)),
    request_body = LinkRequest,
    responses((status = 200, body = LinkResponse), (status = 401, body = ErrorBody),
              (status = 403, body = ErrorBody), (status = 422, body = ErrorBody),
              (status = 503, body = ErrorBody)))]
pub async fn link(
    State(state): State<AppState>,
    headers: HeaderMap,
    VerifiedUser(session): VerifiedUser,
    ApiPath(provider): ApiPath<String>,
    ApiJson(body): ApiJson<LinkRequest>,
) -> Result<Response, ApiError> {
    let provider = Provider::parse(&state, &provider)?;
    let subject = session.user_id.to_string();
    rate_limit::check(&state, "oidc.link", &subject, 10, 900).await?;
    let stored: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM password_credentials WHERE user_id = $1")
            .bind(session.user_id)
            .fetch_optional(&state.pool)
            .await?;
    if stored.is_some() {
        let given = body
            .password
            .filter(|p| p.chars().count() <= PASSWORD_MAX)
            .ok_or_else(|| ApiError::field("password", "required"))?;
        if !password::verify(given, stored).await? {
            return Err(ApiError::field("password", "invalid"));
        }
    } else {
        let recent: bool = sqlx::query_scalar(
            "SELECT COALESCE(reauthenticated_at > now() - interval '5 minutes', false)
             FROM sessions WHERE id = $1",
        )
        .bind(session.session_id)
        .fetch_one(&state.pool)
        .await?;
        if !recent {
            return Err(ApiError::Forbidden);
        }
    }
    let user = Some(session.user_id);
    let (authorization_url, cookie) = begin(&state, &headers, provider, "profile", user).await?;
    let mut response = Json(LinkResponse { authorization_url }).into_response();
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(response)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Transaction {
    state_hash: Vec<u8>,
    nonce: String,
    pkce_verifier_enc: Vec<u8>,
    return_key: String,
    linking_user_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    aud: Value,
    azp: Option<String>,
    iat: i64,
    nonce: Option<String>,
    tid: Option<String>,
    email: Option<String>,
    email_verified: Option<Value>,
    name: Option<String>,
}

/// Signature, issuer, audience, time window and nonce of the ID token.
async fn validate(
    provider: Provider,
    config: &OidcConfig,
    tenant_mode: &str,
    discovery: &Discovery,
    token: &str,
    nonce: &str,
) -> anyhow::Result<Claims> {
    let header = decode_header(token)?;
    let kid = header.kid.ok_or_else(|| anyhow::anyhow!("no key id"))?;
    let keys: Value = http()?
        .get(&discovery.jwks_uri)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let key = keys["keys"]
        .as_array()
        .and_then(|keys| keys.iter().find(|k| k["kid"] == kid.as_str()))
        .filter(|k| k["kty"] == "RSA")
        .ok_or_else(|| anyhow::anyhow!("unknown key"))?;
    let part = |name: &str| key[name].as_str().unwrap_or_default();
    let decoding = DecodingKey::from_rsa_components(part("n"), part("e"))?;
    // RS256 only: the header never chooses the algorithm.
    let mut rules = Validation::new(Algorithm::RS256);
    rules.set_audience(&[&config.client_id]);
    rules.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    rules.validate_nbf = true;
    rules.leeway = 60;
    let claims = decode::<Claims>(token, &decoding, &rules)?.claims;

    anyhow::ensure!(claims.nonce.as_deref() == Some(nonce), "nonce");
    anyhow::ensure!(claims.iat <= chrono::Utc::now().timestamp() + 300, "iat");
    let audiences = claims.aud.as_array().map_or(1, Vec::len);
    anyhow::ensure!(
        claims
            .azp
            .as_ref()
            .map_or(audiences == 1, |azp| *azp == config.client_id),
        "authorized party"
    );
    let issuer = match provider {
        Provider::Google => {
            // Google documents both spellings of its issuer.
            let bare = !config.mock && claims.iss == "accounts.google.com";
            anyhow::ensure!(claims.iss == discovery.issuer || bare, "issuer");
            discovery.issuer.clone()
        }
        Provider::Microsoft => {
            let tid = claims.tid.as_deref().unwrap_or_default();
            anyhow::ensure!(Uuid::parse_str(tid).is_ok(), "tenant");
            let allowed = match tenant_mode {
                "common" => true,
                "organizations" => tid != CONSUMER_TENANT,
                "consumers" => tid == CONSUMER_TENANT,
                tenant => tid.eq_ignore_ascii_case(tenant),
            };
            anyhow::ensure!(allowed, "tenant not allowed");
            let expected = discovery.issuer.replace("{tenantid}", tid);
            anyhow::ensure!(claims.iss == expected, "issuer");
            // Multi-tenant keys are themselves bound to an issuer.
            if let Some(bound) = key["issuer"].as_str() {
                anyhow::ensure!(bound.replace("{tenantid}", tid) == expected, "key issuer");
            }
            expected
        }
    };
    anyhow::ensure!(!claims.sub.is_empty() && claims.sub.len() <= 255, "subject");
    Ok(Claims {
        iss: issuer,
        ..claims
    })
}

async fn exchange(
    state: &AppState,
    (provider, config): (Provider, &OidcConfig),
    transaction: &Transaction,
    code: &str,
) -> anyhow::Result<Claims> {
    let context = URL_SAFE_NO_PAD.encode(&transaction.state_hash);
    anyhow::ensure!(transaction.pkce_verifier_enc.len() > 12, "verifier");
    let (iv, sealed) = transaction.pkce_verifier_enc.split_at(12);
    let verifier = crypto::open(&state.config.job_encryption_key(), &context, sealed, iv)
        .ok_or_else(|| anyhow::anyhow!("verifier"))?;
    let discovery = discover(provider, config).await?;
    let response: Value = http()?
        .post(&discovery.token_endpoint)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &redirect_uri(state, provider)),
            ("client_id", &config.client_id),
            ("client_secret", config.client_secret.expose()),
            ("code_verifier", &verifier),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let token = response["id_token"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("no id token"))?;
    validate(
        provider,
        config,
        &state.config.microsoft_tenant_mode,
        &discovery,
        token,
        &transaction.nonce,
    )
    .await
}

/// The account for this provider identity, creating a limited one for a new person.
/// `Err` is the fixed error code shown to the browser.
async fn account(
    conn: &mut PgConnection,
    state: &AppState,
    provider: Provider,
    claims: &Claims,
) -> Result<Result<Uuid, &'static str>, ApiError> {
    let known: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT u.id, u.status <> 'suspended' AND u.anonymized_at IS NULL
         FROM external_identities e JOIN users u ON u.id = e.user_id
         WHERE e.provider = $1 AND e.issuer = $2 AND e.subject = $3",
    )
    .bind(provider.name())
    .bind(&claims.iss)
    .bind(&claims.sub)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((user_id, usable)) = known {
        return Ok(if usable {
            Ok(user_id)
        } else {
            Err("oidc_failed")
        });
    }
    // Google asserts ownership; Microsoft does not, so local verification always follows.
    let asserted = claims
        .email_verified
        .as_ref()
        .is_some_and(|v| v == &Value::Bool(true) || v == "true");
    let mut errors = Errors::default();
    let email = errors.email("email", claims.email.as_deref().unwrap_or_default());
    if errors.finish().is_err() || (provider == Provider::Google && !asserted) {
        return Ok(Err("oidc_email_required"));
    }
    let name: String = claims
        .name
        .as_deref()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(250)
        .collect();
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO users (email, email_normalized, display_name) VALUES ($1, $2, $3)
         ON CONFLICT (email_normalized) DO NOTHING RETURNING id",
    )
    .bind(&email)
    .bind(normalize_email(&email))
    .bind(&name)
    .fetch_optional(&mut *conn)
    .await?;
    let user_id = match created {
        Some(user_id) => user_id,
        None => match reclaim(conn, &normalize_email(&email), &name).await? {
            Some(user_id) => user_id,
            None if asserted => return Ok(Err("oidc_account_exists")),
            None => {
                super::notify_existing(conn, state, &normalize_email(&email)).await?;
                sqlx::query_scalar(
                    "INSERT INTO users (email, email_normalized, display_name)
                     VALUES ($1, $2 || gen_random_uuid(), $3) RETURNING id",
                )
                .bind(&email)
                .bind(SHADOW_PREFIX)
                .bind(&name)
                .fetch_one(&mut *conn)
                .await?
            }
        },
    };
    attach(conn, user_id, provider, claims).await?;
    Ok(Ok(user_id))
}

/// Takes over a never-verified account without staff ties, as password registration
/// does, and drops the earlier password and mail links.
async fn reclaim(
    conn: &mut PgConnection,
    normalized: &str,
    display_name: &str,
) -> Result<Option<Uuid>, ApiError> {
    let id = super::reclaim_unverified(conn, normalized, display_name).await?;
    if let Some(id) = id {
        sqlx::query("DELETE FROM password_credentials WHERE user_id = $1")
            .bind(id)
            .execute(&mut *conn)
            .await?;
        sqlx::query("DELETE FROM identity_tokens WHERE user_id = $1")
            .bind(id)
            .execute(conn)
            .await?;
    }
    Ok(id)
}

/// False when the identity already belongs to another account.
async fn attach(
    conn: &mut PgConnection,
    user_id: Uuid,
    provider: Provider,
    claims: &Claims,
) -> sqlx::Result<bool> {
    let owner: Uuid = sqlx::query_scalar(
        "INSERT INTO external_identities (user_id, provider, issuer, subject)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (provider, issuer, subject) DO UPDATE SET subject = EXCLUDED.subject
         RETURNING user_id",
    )
    .bind(user_id)
    .bind(provider.name())
    .bind(&claims.iss)
    .bind(&claims.sub)
    .fetch_one(conn)
    .await?;
    Ok(owner == user_id)
}

/// Explicit linking wins over a shadow account holding the same identity.
async fn release_shadow(
    conn: &mut PgConnection,
    provider: Provider,
    claims: &Claims,
) -> Result<(), ApiError> {
    let shadow: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM external_identities e USING users u
         WHERE u.id = e.user_id AND starts_with(u.email_normalized, $4)
           AND e.provider = $1 AND e.issuer = $2 AND e.subject = $3
         RETURNING u.id",
    )
    .bind(provider.name())
    .bind(&claims.iss)
    .bind(&claims.sub)
    .bind(SHADOW_PREFIX)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(user_id) = shadow {
        sessions::revoke_user(conn, user_id).await?;
    }
    Ok(())
}

/// Always redirects to a fixed application page; failures carry only a fixed code.
#[utoipa::path(get, path = "/api/v1/auth/oidc/{provider}/callback", tag = "auth",
    operation_id = "completeOidcLogin",
    params(("provider" = String, Path), CallbackQuery),
    responses((status = 303), (status = 404, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    OptionalSession(session): OptionalSession,
    ApiPath(provider): ApiPath<String>,
    ApiQuery(query): ApiQuery<CallbackQuery>,
) -> Result<Response, ApiError> {
    let (provider, config) = Provider::parse(&state, &provider)?;
    let ip = rate_limit::client_ip(&headers);
    rate_limit::check(&state, "oidc.callback", &ip, 60, 900).await?;
    let base = state.config.public_base_url.as_str();
    let cleared = csrf::set_cookie(FLOW_COOKIE, "", 0)?;
    let failed = |code: &str| redirect(&format!("{base}ingresar?error={code}"), Vec::new());
    let (Some(code), Some(returned), Some(binding)) =
        (query.code, query.state, csrf::cookie(&headers, FLOW_COOKIE))
    else {
        return failed("oidc_failed");
    };
    // Consumed by the first use; another browser cannot even spend it.
    let transaction: Option<Transaction> = sqlx::query_as(
        "UPDATE oidc_transactions SET consumed_at = now()
         WHERE state_hash = $1 AND provider = $2 AND browser_binding_hash = $3
           AND consumed_at IS NULL AND expires_at > now()
         RETURNING state_hash, nonce, pkce_verifier_enc, return_key, linking_user_id",
    )
    .bind(crypto::hash(&returned))
    .bind(provider.name())
    .bind(crypto::hash(binding))
    .fetch_optional(&state.pool)
    .await?;
    let Some(transaction) = transaction else {
        return failed("oidc_failed");
    };
    let Ok(claims) = exchange(&state, (provider, config), &transaction, &code).await else {
        tracing::info!(provider = provider.name(), "provider sign-in rejected");
        return failed("oidc_failed");
    };
    let mut tx = state.pool.begin().await?;
    if let Some(user_id) = transaction.linking_user_id {
        // The same account must still be signed in when the provider answers.
        let same = session.is_some_and(|s| s.user_id == user_id && s.email_verified);
        if same {
            release_shadow(&mut tx, provider, &claims).await?;
        }
        if !same || !attach(&mut tx, user_id, provider, &claims).await? {
            let location = format!("{base}cuenta/perfil?error=oidc_failed");
            return redirect(&location, vec![cleared]);
        }
        tx.commit().await?;
        let location = format!("{base}cuenta/perfil?linked={}", provider.name());
        return redirect(&location, vec![cleared]);
    }
    let user_id = match account(&mut tx, &state, provider, &claims).await? {
        Ok(user_id) => user_id,
        Err(code) => return failed(code),
    };
    if let Some(previous) = csrf::cookie(&headers, csrf::SESSION_COOKIE) {
        sessions::revoke_token(&state.pool, previous).await?;
    }
    let session = sessions::create(&mut tx, &state, user_id).await?;
    let ready: bool = sqlx::query_scalar(
        "SELECT email_verified_at IS NOT NULL AND (
             EXISTS (SELECT 1 FROM memberships WHERE user_id = $1 AND status = 'active')
             OR EXISTS (SELECT 1 FROM clients
                        WHERE linked_user_id = $1 AND profile_completed_at IS NOT NULL))
         FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let page = if ready {
        destination(&transaction.return_key)
    } else {
        "onboarding"
    };
    let max_age = state.config.session_absolute_hours * 3600;
    redirect(
        &format!("{base}{page}"),
        vec![
            csrf::set_cookie(csrf::SESSION_COOKIE, &session.token, max_age)?,
            csrf::set_cookie(csrf::PREAUTH_COOKIE, "", 0)?,
            cleared,
        ],
    )
}
