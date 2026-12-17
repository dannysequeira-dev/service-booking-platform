//! Argon2id on the blocking pool, with bounded concurrency to cap memory use.

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use tokio::sync::{OnceCell, Semaphore};

use crate::{http::error::ApiError, shared::crypto};

static PERMITS: Semaphore = Semaphore::const_new(4);

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    let _permit = PERMITS
        .acquire()
        .await
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("password worker closed")))?;
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("password worker failed")))
}

/// `Argon2::default()` is Argon2id with 19 MiB, 2 iterations, 1 lane (OWASP baseline).
pub async fn hash(password: String) -> Result<String, ApiError> {
    blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|_| ApiError::Internal(anyhow::anyhow!("password hashing failed")))
    })
    .await?
}

/// With no stored hash, verifies against a dummy one so unknown accounts cost the same.
pub async fn verify(password: String, stored: Option<String>) -> Result<bool, ApiError> {
    static DUMMY: OnceCell<String> = OnceCell::const_new();
    let known = stored.is_some();
    let stored = match stored {
        Some(stored) => stored,
        None => DUMMY
            .get_or_try_init(|| hash(crypto::random_token()))
            .await?
            .clone(),
    };
    let matches = blocking(move || {
        PasswordHash::new(&stored).is_ok_and(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
    })
    .await?;
    Ok(known && matches)
}
