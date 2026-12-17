//! Account state transitions shared by the auth and invitation handlers.

use std::collections::BTreeMap;

use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::sessions;
use crate::{
    config::Config,
    http::error::ApiError,
    modules::{
        audit, clients,
        notifications::{self, Email},
    },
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

/// Who proved the mailbox of a never-verified account.
#[derive(Clone, Copy)]
pub enum Proof {
    /// Also proved the credentials set at registration (password or live session).
    Registrant { keep_session: Option<Uuid> },
    /// Proved only the mailbox: whatever was entered before may be someone else's.
    Mailbox,
}

/// Owner of a live, unused link of this purpose, without consuming it.
pub async fn token_owner(
    conn: &mut PgConnection,
    token: &str,
    purpose: Purpose,
) -> Result<Uuid, ApiError> {
    sqlx::query_scalar(
        "SELECT t.user_id FROM identity_tokens t JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = $1 AND t.purpose = $2 AND t.consumed_at IS NULL
           AND t.revoked_at IS NULL AND t.expires_at > now()
           AND u.email_normalized = t.target_email AND u.status <> 'suspended'",
    )
    .bind(crypto::hash(token))
    .bind(purpose.parts().0)
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| ApiError::field("token", "invalid"))
}

pub async fn has_live_token(
    conn: &mut PgConnection,
    user_id: Uuid,
    purpose: Purpose,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM identity_tokens WHERE user_id = $1 AND purpose = $2
             AND consumed_at IS NULL AND revoked_at IS NULL AND expires_at > now())",
    )
    .bind(user_id)
    .bind(purpose.parts().0)
    .fetch_one(conn)
    .await
}

/// Drops what an unproven party entered for this account: WhatsApp opt-in (with a
/// revocation event), legal acceptances and the customer profile.
pub async fn discard_unproven(conn: &mut PgConnection, user_id: Uuid) -> Result<(), ApiError> {
    let linked: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT business_id, id FROM clients WHERE linked_user_id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_all(&mut *conn)
            .await?;
    for (business_id, client_id) in linked {
        clients::reset_whatsapp(
            conn,
            business_id,
            client_id,
            Some(user_id),
            user_id,
            "account_reclaimed",
        )
        .await?;
        sqlx::query(
            "UPDATE clients SET given_names = NULL, family_names = NULL, whatsapp_phone_e164 = NULL,
                    address_country_code = NULL, address_line = NULL, address_province = NULL,
                    address_locality = NULL, address_district = NULL, profile_completed_at = NULL,
                    updated_at = now()
             WHERE business_id = $1 AND id = $2",
        )
        .bind(business_id)
        .bind(client_id)
        .execute(&mut *conn)
        .await?;
    }
    let dropped: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "DELETE FROM legal_acceptances WHERE user_id = $1 RETURNING business_id, document_id",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut businesses: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for (business_id, document_id) in dropped {
        businesses.entry(business_id).or_default().push(document_id);
    }
    for (business_id, documents) in businesses {
        audit::record(
            conn,
            business_id,
            None,
            "account.unproven_data_discarded",
            "user",
            user_id,
            json!({ "documentIds": documents }),
        )
        .await?;
    }
    Ok(())
}

/// Marks the mailbox proven and sends the welcome mail exactly once. Nobody had shown
/// ownership before, so provider links and other sessions created until then are removed.
pub async fn activate(
    conn: &mut PgConnection,
    config: &Config,
    user_id: Uuid,
    proof: Proof,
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
    let mailbox_only = matches!(proof, Proof::Mailbox);
    match proof {
        Proof::Registrant { keep_session } => {
            sessions::revoke_others(conn, user_id, keep_session).await?;
        }
        Proof::Mailbox => {
            sessions::revoke_user(conn, user_id).await?;
            discard_unproven(conn, user_id).await?;
        }
    }
    // A registrant keeps the provider identity the account was created with; such an
    // account has no password.
    sqlx::query(
        "DELETE FROM external_identities WHERE user_id = $1 AND ($2 OR EXISTS (
             SELECT 1 FROM password_credentials WHERE user_id = $1))",
    )
    .bind(user_id)
    .bind(mailbox_only)
    .execute(&mut *conn)
    .await?;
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
