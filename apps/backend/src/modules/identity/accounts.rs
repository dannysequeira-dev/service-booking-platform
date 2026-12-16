//! Account state transitions shared by the auth and invitation handlers.

use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::sessions;
use crate::{
    config::Config,
    http::error::ApiError,
    modules::notifications::{self, Email},
    shared::crypto,
};

#[derive(Clone, Copy)]
pub enum Purpose {
    VerifyEmail,
    ResetPassword,
}

impl Purpose {
    fn parts(self) -> (&'static str, &'static str, Duration) {
        match self {
            Self::VerifyEmail => (
                "verify_email",
                notifications::VERIFY_EMAIL,
                Duration::hours(24),
            ),
            Self::ResetPassword => (
                "reset_password",
                notifications::RESET_PASSWORD,
                Duration::minutes(30),
            ),
        }
    }
}

/// Revokes earlier tokens of the same purpose, then stores a new hash and its mail job.
pub async fn issue_token(
    conn: &mut PgConnection,
    config: &Config,
    user_id: Uuid,
    email: &str,
    normalized: &str,
    purpose: Purpose,
) -> Result<(), ApiError> {
    let (name, event_type, lifetime) = purpose.parts();
    sqlx::query(
        "UPDATE identity_tokens SET revoked_at = now()
         WHERE user_id = $1 AND purpose = $2 AND consumed_at IS NULL AND revoked_at IS NULL",
    )
    .bind(user_id)
    .bind(name)
    .execute(&mut *conn)
    .await?;
    let token = crypto::random_token();
    let expires_at = Utc::now() + lifetime;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO identity_tokens (user_id, purpose, token_hash, target_email, expires_at)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(user_id)
    .bind(name)
    .bind(crypto::hash(&token))
    .bind(normalized)
    .bind(expires_at)
    .fetch_one(&mut *conn)
    .await?;
    notifications::enqueue_email(
        conn,
        config,
        Email {
            event_type,
            business_id: None,
            user_id: Some(user_id),
            recipient: email,
            payload: json!({}),
            dedupe_key: format!("{name}:{id}"),
            secret: Some((&token, expires_at)),
        },
    )
    .await
}

/// One-use consume, bound to the address the token was sent to.
pub async fn consume_token(
    conn: &mut PgConnection,
    token: &str,
    purpose: Purpose,
) -> Result<Uuid, ApiError> {
    sqlx::query_scalar(
        "UPDATE identity_tokens t SET consumed_at = now() FROM users u
         WHERE t.token_hash = $1 AND t.purpose = $2 AND t.consumed_at IS NULL
           AND t.revoked_at IS NULL AND t.expires_at > now() AND u.id = t.user_id
           AND u.email_normalized = t.target_email AND u.status <> 'suspended'
         RETURNING t.user_id",
    )
    .bind(crypto::hash(token))
    .bind(purpose.parts().0)
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| ApiError::field("token", "invalid"))
}

/// Marks the mailbox proven and sends the welcome mail exactly once.
/// `drop_unproven_access`: before the first proof nobody had shown ownership, so
/// sessions and provider links created until then are removed.
pub async fn activate(
    conn: &mut PgConnection,
    config: &Config,
    user_id: Uuid,
    drop_unproven_access: bool,
) -> Result<(), ApiError> {
    let first: Option<String> = sqlx::query_scalar(
        "UPDATE users SET email_verified_at = now(), status = 'active', updated_at = now()
         WHERE id = $1 AND email_verified_at IS NULL RETURNING email",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(email) = first else {
        return Ok(());
    };
    if drop_unproven_access {
        sessions::revoke_user(conn, user_id).await?;
        sqlx::query("DELETE FROM external_identities WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *conn)
            .await?;
    }
    notifications::enqueue_email(
        conn,
        config,
        Email {
            event_type: notifications::WELCOME,
            business_id: None,
            user_id: Some(user_id),
            recipient: &email,
            payload: json!({}),
            dedupe_key: format!("welcome:{user_id}"),
            secret: None,
        },
    )
    .await
}

pub async fn set_password(
    conn: &mut PgConnection,
    user_id: Uuid,
    password_hash: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO password_credentials (user_id, password_hash) VALUES ($1, $2)
         ON CONFLICT (user_id) DO UPDATE SET password_hash = $2, updated_at = now()",
    )
    .bind(user_id)
    .bind(password_hash)
    .execute(conn)
    .await?;
    Ok(())
}
