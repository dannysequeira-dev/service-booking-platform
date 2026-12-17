//! Router-level checks of the shared middleware. No database needed.

use std::{collections::HashMap, sync::Arc};

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    response::Response,
};
use booking_api::{
    app::{router, AppState},
    config::Config,
    db,
    http::csrf,
};
use tower::ServiceExt;

const ORIGIN: &str = "https://localhost:8443";
const SECRET: &str = "test-session-secret-0123456789abcdef";

async fn send(request: Request<Body>) -> Response {
    let vars: HashMap<String, String> = [
        ("APP_ENV", "test"),
        ("PUBLIC_BASE_URL", ORIGIN),
        // Port 1 is closed: readiness must report unavailable.
        ("DATABASE_URL", "postgresql://u:p@127.0.0.1:1/app"),
        ("SESSION_SIGNING_SECRET", SECRET),
        (
            "JOB_PAYLOAD_ENCRYPTION_KEY",
            "test-job-key-0123456789abcdefghijklm",
        ),
        ("EMAIL_DRIVER", "fake"),
        ("EMAIL_FROM", "appointments@example.test"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let config = Arc::new(Config::from_vars(&vars).unwrap());
    let pool = db::connect_lazy(config.database_url.expose()).unwrap();
    router(AppState { pool, config })
        .oneshot(request)
        .await
        .unwrap()
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn health_and_security_headers() {
    for path in ["/health/live", "/api/v1/health/live"] {
        let response = send(get(path)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert!(response.headers().contains_key("x-request-id"));
    }
    let ready = send(get("/api/v1/health/ready")).await;
    assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn unknown_routes_use_the_error_shape() {
    let response = send(get("/api/v1/nope")).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let id = response.headers()["x-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    assert_eq!(body["error"]["requestId"], id.as_str());
}

#[tokio::test]
async fn unsafe_methods_require_origin_and_token() {
    let token = csrf::token(SECRET.as_bytes(), "abc").unwrap();
    let wrong = csrf::token(SECRET.as_bytes(), "other").unwrap();
    let post = |origin: Option<&str>, token: Option<&str>| {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/nope")
            .header(header::COOKIE, "__Host-preauth=abc");
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(token) = token {
            builder = builder.header(csrf::CSRF_HEADER, token);
        }
        builder.body(Body::empty()).unwrap()
    };
    for request in [
        post(None, Some(&token)),
        post(Some("https://evil.test"), Some(&token)),
        post(Some(ORIGIN), None),
        post(Some(ORIGIN), Some(&wrong)),
    ] {
        assert_eq!(send(request).await.status(), StatusCode::FORBIDDEN);
    }
    // Passes the guard and reaches routing.
    let allowed = send(post(Some(ORIGIN), Some(&token))).await;
    assert_eq!(allowed.status(), StatusCode::NOT_FOUND);
}
