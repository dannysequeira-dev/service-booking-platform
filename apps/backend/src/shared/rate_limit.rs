//! Fixed-window counters in PostgreSQL: one atomic upsert per check.

use axum::http::HeaderMap;
use chrono::{DateTime, Utc};

use super::crypto;
use crate::{app::AppState, http::error::ApiError};

/// Set by the Nginx ingress, the only route to the API, which overwrites client values.
pub fn client_ip(headers: &HeaderMap) -> &str {
    headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("unknown")
}

pub async fn check(
    state: &AppState,
    scope: &str,
    subject: &str,
    limit: i32,
    window_secs: i64,
) -> Result<(), ApiError> {
    let secret = state.config.session_secret.expose().as_bytes();
    let key = crypto::keyed_hash(secret, scope, subject)?;
    let now = Utc::now().timestamp();
    let start = now - now.rem_euclid(window_secs);
    let timestamp = |seconds| {
        DateTime::<Utc>::from_timestamp(seconds, 0)
            .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("clock out of range")))
    };
    let count: i32 = sqlx::query_scalar(
        "INSERT INTO rate_limits (key_hash, window_start, expires_at) VALUES ($1, $2, $3)
         ON CONFLICT (key_hash, window_start) DO UPDATE SET count = rate_limits.count + 1
         RETURNING count",
    )
    .bind(key)
    .bind(timestamp(start)?)
    .bind(timestamp(start + window_secs)?)
    .fetch_one(&state.pool)
    .await?;
    if count > limit {
        return Err(ApiError::RateLimited {
            retry_after_secs: (start + window_secs - now).max(1) as u64,
        });
    }
    Ok(())
}
