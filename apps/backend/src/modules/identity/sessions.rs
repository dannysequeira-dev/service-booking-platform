//! Opaque server sessions. Only the SHA-256 of the cookie value is stored.

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{app::AppState, http::csrf, http::error::ApiError, shared::crypto};

#[derive(Debug, Clone, Copy, sqlx::FromRow)]
pub struct Session {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub email_verified: bool,
}

/// Cookie value and its CSRF token.
pub struct NewSession {
    pub token: String,
    pub csrf_token: String,
}

pub async fn create(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
) -> Result<NewSession, ApiError> {
    let token = crypto::random_token();
    let csrf_token = csrf::token(state.config.session_secret.expose().as_bytes(), &token)?;
    let idle = (state.config.session_idle_minutes * 60) as f64;
    let absolute = (state.config.session_absolute_hours * 3600) as f64;
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, csrf_token_hash, reauthenticated_at,
                               idle_expires_at, absolute_expires_at)
         VALUES ($1, $2, $3, now(), now() + make_interval(secs => LEAST($4, $5)),
                 now() + make_interval(secs => $5))",
    )
    .bind(user_id)
    .bind(crypto::hash(&token))
    .bind(crypto::hash(&csrf_token))
    .bind(idle)
    .bind(absolute)
    .execute(conn)
    .await?;
    Ok(NewSession { token, csrf_token })
}

/// Live session for a cookie value, sliding the idle expiry (at most once a minute).
pub async fn load(state: &AppState, token: &str) -> Result<Option<Session>, ApiError> {
    let session: Option<Session> = sqlx::query_as(
        "SELECT s.id AS session_id, s.user_id, u.email_verified_at IS NOT NULL AS email_verified
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.idle_expires_at > now()
           AND s.absolute_expires_at > now() AND u.status <> 'suspended'
           AND u.anonymized_at IS NULL",
    )
    .bind(crypto::hash(token))
    .fetch_optional(&state.pool)
    .await?;
    if let Some(session) = session {
        sqlx::query(
            "UPDATE sessions SET last_seen_at = now(),
                    idle_expires_at = LEAST(now() + make_interval(secs => $2), absolute_expires_at)
             WHERE id = $1 AND last_seen_at < now() - interval '1 minute'",
        )
        .bind(session.session_id)
        .bind((state.config.session_idle_minutes * 60) as f64)
        .execute(&state.pool)
        .await?;
    }
    Ok(session)
}

pub async fn revoke_token(pool: &PgPool, token: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(crypto::hash(token))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn revoke_others(
    conn: &mut PgConnection,
    user_id: Uuid,
    keep: Option<Uuid>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE sessions SET revoked_at = now()
         WHERE user_id = $1 AND revoked_at IS NULL AND id IS DISTINCT FROM $2",
    )
    .bind(user_id)
    .bind(keep)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn revoke_user(conn: &mut PgConnection, user_id: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user_id)
        .execute(conn)
        .await?;
    Ok(())
}
