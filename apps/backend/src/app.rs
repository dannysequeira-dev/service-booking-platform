use std::{net::SocketAddr, sync::Arc};

use anyhow::Context;
use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    middleware::{from_fn, from_fn_with_state},
    routing::get,
    Json, Router,
};
use sqlx::PgPool;
use tower_http::catch_panic::CatchPanicLayer;

use crate::{
    config::Config,
    db,
    http::{error::ApiError, middleware},
    modules,
};

/// Default body limit; upload routes raise it on their own route.
const BODY_LIMIT: usize = 64 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
}

pub fn router(state: AppState) -> Router {
    let health = Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready));
    let api = Router::new().merge(health.clone()).merge(modules::routes());

    Router::new()
        .merge(health)
        .nest("/api/v1", api)
        .fallback(|| async { ApiError::NotFound })
        .method_not_allowed_fallback(|| async { ApiError::MethodNotAllowed })
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        // The last layer is outermost: context > headers > panic > timeout > csrf.
        .layer(from_fn_with_state(state.clone(), middleware::csrf_guard))
        .layer(from_fn(middleware::timeout))
        .layer(from_fn(middleware::trusted_client_ip))
        .layer(CatchPanicLayer::custom(middleware::panic_response))
        .layer(from_fn(middleware::security_headers))
        .layer(from_fn(middleware::request_context))
        .with_state(state)
}

async fn live() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

async fn ready(State(state): State<AppState>) -> (StatusCode, Json<serde_json::Value>) {
    let database = db::ping(&state.pool).await.is_ok();
    let migrations = database && db::migrations_applied(&state.pool).await.unwrap_or(false);
    let (code, status) = if migrations {
        (StatusCode::OK, "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    };
    let body =
        serde_json::json!({ "status": status, "database": database, "migrations": migrations });
    (code, Json(body))
}

pub async fn serve(config: Arc<Config>) -> anyhow::Result<()> {
    let pool = db::connect_lazy(config.database_url.expose())?;
    let listener = tokio::net::TcpListener::bind(config.api_bind)
        .await
        .context("cannot bind API_BIND")?;
    tracing::info!(bind = %config.api_bind, "api listening");
    let state = AppState {
        pool: pool.clone(),
        config,
    };
    let service = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    pool.close().await;
    tracing::info!("api stopped");
    Ok(())
}

/// Resolves on SIGTERM (container stop) or Ctrl-C.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
