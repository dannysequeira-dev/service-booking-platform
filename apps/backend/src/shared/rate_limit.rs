//! Fixed-window counters in PostgreSQL: one atomic upsert per check.

use std::net::IpAddr;

use axum::http::HeaderMap;
use chrono::{DateTime, Utc};

use super::crypto;
use crate::{app::AppState, http::error::ApiError};

/// `X-Real-IP` as normalized by `middleware::trusted_client_ip`. IPv6 clients are
/// grouped by /64, the smallest block one subscriber usually controls.
pub fn client_ip(headers: &HeaderMap) -> String {
    let Some(raw) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) else {
        return "unknown".to_owned();
    };
    match raw.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
        Ok(IpAddr::V6(ip)) => {
            let [a, b, c, d, ..] = ip.segments();
            format!("{a:x}:{b:x}:{c:x}:{d:x}::/64")
        }
        Ok(ip) => ip.to_string(),
        Err(_) => "unknown".to_owned(),
    }
}

/// Counts one event. Returns the total in the current window and the seconds left in it.
pub async fn hit(
    state: &AppState,
    scope: &str,
    subject: &str,
    window_secs: i64,
) -> Result<(i32, u64), ApiError> {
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
    Ok((count, (start + window_secs - now).max(1) as u64))
}

/// 429 once the limit is passed. For subjects the caller controls (address, account).
pub async fn check(
    state: &AppState,
    scope: &str,
    subject: &str,
    limit: i32,
    window_secs: i64,
) -> Result<(), ApiError> {
    let (count, retry_after_secs) = hit(state, scope, subject, window_secs).await?;
    if count > limit {
        return Err(ApiError::RateLimited { retry_after_secs });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_ipv6_by_prefix() {
        let ip = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert("x-real-ip", value.parse().unwrap());
            client_ip(&headers)
        };
        assert_eq!(ip("2001:db8:1:2:aaaa::1"), ip("2001:db8:1:2:bbbb::9"));
        assert_ne!(ip("2001:db8:1:2::1"), ip("2001:db8:1:3::1"));
        assert_eq!(ip("::ffff:192.0.2.1"), "192.0.2.1");
        assert_eq!(ip("not-an-address"), "unknown");
    }
}
