//! Random tokens, hashing and authenticated encryption of delayed job secrets.

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};

use crate::http::error::ApiError;

/// 256 random bits, base64url. Store only [`hash`] of it.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Keyed hash, for values that must not be recoverable by guessing (IP, email).
pub fn keyed_hash(secret: &[u8], scope: &str, subject: &str) -> Result<Vec<u8>, ApiError> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("invalid hash key")))?;
    for part in [scope, "\0", subject] {
        mac.update(part.as_bytes());
    }
    Ok(mac.finalize().into_bytes().to_vec())
}

/// AES-256-GCM. `context` is authenticated so a ciphertext cannot be moved to another job.
pub fn seal(key: &[u8; 32], context: &str, plain: &str) -> Result<(Vec<u8>, Vec<u8>), ApiError> {
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let payload = Payload {
        msg: plain.as_bytes(),
        aad: context.as_bytes(),
    };
    let sealed = Aes256Gcm::new(key.into())
        .encrypt(Nonce::from_slice(&nonce), payload)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("encryption failed")))?;
    Ok((sealed, nonce.to_vec()))
}

pub fn open(key: &[u8; 32], context: &str, sealed: &[u8], nonce: &[u8]) -> Option<String> {
    if nonce.len() != 12 {
        return None;
    }
    let payload = Payload {
        msg: sealed,
        aad: context.as_bytes(),
    };
    let plain = Aes256Gcm::new(key.into())
        .decrypt(Nonce::from_slice(nonce), payload)
        .ok()?;
    String::from_utf8(plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_is_bound_to_context_and_key() {
        let key = [7u8; 32];
        let (sealed, nonce) = seal(&key, "job-a", "token").unwrap();
        assert_eq!(
            open(&key, "job-a", &sealed, &nonce).as_deref(),
            Some("token")
        );
        assert!(open(&key, "job-b", &sealed, &nonce).is_none());
        assert!(open(&[8u8; 32], "job-a", &sealed, &nonce).is_none());
    }
}
