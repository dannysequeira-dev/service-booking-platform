use std::{
    any::Any,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use axum::{
    extract::{ConnectInfo, MatchedPath, Request, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};
use tracing::Instrument;
use uuid::Uuid;

use super::{csrf, error::ApiError};
use crate::app::AppState;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Authenticated by provider signature instead of cookies.
const WEBHOOK_PREFIX: &str = "/api/v1/webhooks/";

tokio::task_local! {
    static REQUEST_ID: Uuid;
}

/// ID of the request being handled (a fresh one outside a request).
pub fn current_request_id() -> Uuid {
    REQUEST_ID
        .try_with(|id| *id)
        .unwrap_or_else(|_| Uuid::new_v4())
}

/// Server-generated request ID and one access log line. Logs the route template,
/// never the raw path, query string, headers or bodies.
pub async fn request_context(request: Request, next: Next) -> Response {
    let id = Uuid::new_v4();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_owned(), |p| p.as_str().to_owned());
    let span = tracing::info_span!("request", request_id = %id, method = %request.method(), route);
    let started = Instant::now();
    let handled = async move {
        let response = next.run(request).await;
        tracing::info!(
            status = response.status().as_u16(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "request completed"
        );
        response
    };
    let mut response = REQUEST_ID.scope(id, handled.instrument(span)).await;
    if let Ok(value) = HeaderValue::from_str(&id.to_string()) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-request-id"), value);
    }
    response
}

/// `X-Real-IP` is believed only from the ingress network. A peer with a public address
/// is not the reverse proxy, so its header is replaced by the address it really has.
pub async fn trusted_client_ip(mut request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip().to_canonical());
    if let Some(peer) = peer {
        overwrite_untrusted(request.headers_mut(), peer);
    }
    next.run(request).await
}

fn overwrite_untrusted(headers: &mut HeaderMap, peer: IpAddr) {
    let proxy = match peer {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback(),
        // fc00::/7 (unique local) or ::1.
        IpAddr::V6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
    };
    if !proxy {
        if let Ok(value) = HeaderValue::from_str(&peer.to_string()) {
            headers.insert("x-real-ip", value);
        }
    }
}

/// Adds defaults only where the handler did not set the header itself
/// (the public photo route may set its own `Cache-Control`).
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; frame-ancestors 'none'",
        ),
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
        (
            HeaderName::from_static("permissions-policy"),
            "camera=(), microphone=(), geolocation=()",
        ),
    ] {
        headers
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    }
    response
}

pub async fn timeout(request: Request, next: Next) -> Response {
    tokio::time::timeout(REQUEST_TIMEOUT, next.run(request))
        .await
        .unwrap_or_else(|_| ApiError::Timeout.into_response())
}

pub fn panic_response(_: Box<dyn Any + Send + 'static>) -> Response {
    ApiError::Internal(anyhow::anyhow!("handler panicked")).into_response()
}

/// Deny by default: every unsafe method needs the exact `Origin` and a CSRF token.
pub async fn csrf_guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let safe = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    if !safe && !request.uri().path().starts_with(WEBHOOK_PREFIX) {
        let headers = request.headers();
        let secret = state.config.session_secret.expose().as_bytes();
        let checked = csrf::check_origin(headers, &state.config.public_origin)
            .and_then(|()| csrf::check_token(headers, secret));
        if let Err(error) = checked {
            return error.into_response();
        }
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_peers_may_name_the_client() {
        for (peer, expected) in [("10.1.2.3", "198.51.100.1"), ("203.0.113.9", "203.0.113.9")] {
            let mut headers = HeaderMap::new();
            headers.insert("x-real-ip", HeaderValue::from_static("198.51.100.1"));
            overwrite_untrusted(&mut headers, peer.parse().unwrap());
            assert_eq!(headers["x-real-ip"], expected);
        }
    }
}
