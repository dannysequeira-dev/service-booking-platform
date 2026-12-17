//! Origin and CSRF helpers. The token is an HMAC of the session cookie (or, before
//! login, the pre-auth cookie), so nothing needs to be stored server side.

use axum::http::{header, HeaderMap, HeaderValue};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use super::error::ApiError;

pub const SESSION_COOKIE: &str = "__Host-session";
pub const PREAUTH_COOKIE: &str = "__Host-preauth";
pub const CSRF_HEADER: &str = "x-csrf-token";

/// Value of a cookie from the request, if present and non-empty.
pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, value)| *key == name && !value.is_empty())
        .map(|(_, value)| value)
}

/// The cookie the CSRF token is bound to: session first, then pre-auth.
pub fn binding(headers: &HeaderMap) -> Option<&str> {
    cookie(headers, SESSION_COOKIE).or_else(|| cookie(headers, PREAUTH_COOKIE))
}

/// `Set-Cookie` value for a `__Host-` cookie. `max_age_secs = 0` clears it.
/// `value` must be a base64url or hex token.
pub fn set_cookie(name: &str, value: &str, max_age_secs: u64) -> Result<HeaderValue, ApiError> {
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}"
    ))
    .map_err(|_| ApiError::Internal(anyhow::anyhow!("invalid cookie value")))
}

fn mac(secret: &[u8], binding: &str) -> Result<Hmac<Sha256>, ApiError> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("invalid CSRF key")))?;
    mac.update(b"csrf-v1\0");
    mac.update(binding.as_bytes());
    Ok(mac)
}

pub fn token(secret: &[u8], binding: &str) -> Result<String, ApiError> {
    Ok(URL_SAFE_NO_PAD.encode(mac(secret, binding)?.finalize().into_bytes()))
}

/// The `Origin` header must equal the configured public origin exactly.
pub fn check_origin(headers: &HeaderMap, public_origin: &str) -> Result<(), ApiError> {
    match headers.get(header::ORIGIN) {
        Some(origin) if origin.as_bytes() == public_origin.as_bytes() => Ok(()),
        _ => Err(ApiError::Forbidden),
    }
}

/// Constant-time check of `X-CSRF-Token` against the binding cookie.
pub fn check_token(headers: &HeaderMap, secret: &[u8]) -> Result<(), ApiError> {
    let binding = binding(headers).ok_or(ApiError::Forbidden)?;
    let presented = headers
        .get(CSRF_HEADER)
        .and_then(|value| URL_SAFE_NO_PAD.decode(value.as_bytes()).ok())
        .ok_or(ApiError::Forbidden)?;
    mac(secret, binding)?
        .verify_slice(&presented)
        .map_err(|_| ApiError::Forbidden)
}
