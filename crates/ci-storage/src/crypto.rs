//! Authenticated symmetric encryption (AES-256-GCM) for secrets stored at rest.
//!
//! Uses `aws-lc-rs` (already linked by `jsonwebtoken`) with a random 96-bit nonce
//! per encryption call. Ciphertext format: `enc:v1:<hex(nonce[12] || ct || tag)>`.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ci_common::{AppError, AppResult};
use rand::Rng;
use sha2::{Digest, Sha256};

const ENC_PREFIX: &str = "enc:v1:";
const NONCE_LEN: usize = 12;

/// Encrypts `plaintext` with a 32-byte key using AES-256-GCM.
pub fn encrypt_secret(key_bytes: &[u8; 32], plaintext: &str) -> AppResult<String> {
    let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
        .map_err(|_| AppError::Internal("invalid encryption key".into()))?;
    let key = LessSafeKey::new(unbound);

    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rng().fill(&mut nonce_bytes);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| AppError::Internal("secret encryption failed".into()))?;

    let mut combined = Vec::with_capacity(NONCE_LEN + in_out.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&in_out);
    Ok(format!("{ENC_PREFIX}{}", hex::encode(combined)))
}

/// Decrypts a value previously produced by `encrypt_secret`.
pub fn decrypt_secret(key_bytes: &[u8; 32], stored: &str) -> AppResult<String> {
    let Some(hex_body) = stored.strip_prefix(ENC_PREFIX) else {
        return Err(AppError::Internal("invalid encrypted secret format".into()));
    };
    let mut combined =
        hex::decode(hex_body).map_err(|_| AppError::Internal("corrupted secret hex".into()))?;
    if combined.len() <= NONCE_LEN {
        return Err(AppError::Internal("truncated encrypted secret".into()));
    }

    let (nonce_slice, ct_slice) = combined.split_at_mut(NONCE_LEN);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(nonce_slice);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
        .map_err(|_| AppError::Internal("invalid encryption key".into()))?;
    let key = LessSafeKey::new(unbound);

    let plain = key
        .open_in_place(nonce, Aad::empty(), ct_slice)
        .map_err(|_| AppError::Internal("secret decryption failed".into()))?;
    String::from_utf8(plain.to_vec())
        .map_err(|_| AppError::Internal("decrypted secret is not valid utf-8".into()))
}

/// Derives a deterministic 32-byte key from an arbitrary secret string via SHA-256.
pub fn derive_key_from_passphrase(secret: &str) -> [u8; 32] {
    let digest = Sha256::digest(secret.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Returns a short non-sensitive SHA-256 fingerprint prefix (e.g. `ab12cd34`).
pub fn secret_fingerprint(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    hex::encode(&digest[..4])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_gcm_roundtrip_and_tamper_detection() {
        let key = derive_key_from_passphrase("unit-test-master-key-0123456789");
        let secret = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc123\n-----END OPENSSH PRIVATE KEY-----";
        let enc = encrypt_secret(&key, secret).unwrap();
        assert!(enc.starts_with(ENC_PREFIX));
        assert!(!enc.contains("OPENSSH"));
        assert_eq!(decrypt_secret(&key, &enc).unwrap(), secret);

        let wrong_key = derive_key_from_passphrase("wrong-key");
        assert!(decrypt_secret(&wrong_key, &enc).is_err());

        let mut tampered = enc.clone();
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'a' { 'b' } else { 'a' });
        assert!(decrypt_secret(&key, &tampered).is_err());
    }
}
