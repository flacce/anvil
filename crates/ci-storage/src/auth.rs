use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use chrono::Utc;
use ci_common::{AppError, AppResult, UserRole};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use rand::Rng;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub username: String,
    pub role: UserRole,
    pub access_roles: Vec<String>,
    pub exp: usize,
    pub iat: usize,
}

#[derive(Clone)]
pub struct JwtService {
    encoding: EncodingKey,
    decoding: DecodingKey,
    ttl_secs: i64,
}

impl JwtService {
    pub fn new(secret: &str, ttl_secs: i64) -> AppResult<Self> {
        if secret.len() < 16 {
            return Err(AppError::Internal("JWT secret too short".to_string()));
        }
        Ok(Self {
            encoding: EncodingKey::from_secret(secret.as_bytes())
                .map_err(|e| AppError::Internal(format!("invalid JWT encoding key: {e}")))?,
            decoding: DecodingKey::from_secret(secret.as_bytes())
                .map_err(|e| AppError::Internal(format!("invalid JWT decoding key: {e}")))?,
            ttl_secs,
        })
    }

    pub fn issue(
        &self,
        user_id: Uuid,
        username: &str,
        role: UserRole,
        access_roles: &[String],
    ) -> AppResult<String> {
        let now = Utc::now().timestamp();
        let claims = Claims {
            sub: user_id.to_string(),
            username: username.to_string(),
            role,
            access_roles: access_roles.to_vec(),
            iat: now as usize,
            exp: (now + self.ttl_secs) as usize,
        };
        encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
            .map_err(|e| AppError::Internal(format!("jwt encode failed: {e}")))
    }

    pub fn verify(&self, token: &str) -> AppResult<Claims> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.validate_exp = true;
        decode::<Claims>(token, &self.decoding, &validation)
            .map(|data| data.claims)
            .map_err(|_| AppError::Unauthorized("invalid or expired token".to_string()))
    }
}

pub fn hash_password(password: &str) -> AppResult<String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .ok()
        .and_then(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .ok()
        })
        .is_some()
}

pub fn generate_random_password(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut rng = rand::rng();
    (0..len)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect()
}

pub fn generate_hex_secret(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    rand::rng().fill(&mut buf[..]);
    hex::encode(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwt_issue_and_verify_roundtrip() {
        let svc = JwtService::new("0123456789abcdef0123456789abcdef", 3600).unwrap();
        let uid = Uuid::new_v4();
        let token = svc
            .issue(uid, "admin", UserRole::Admin, &["admin".to_string()])
            .unwrap();
        let claims = svc.verify(&token).unwrap();
        assert_eq!(claims.sub, uid.to_string());
        assert_eq!(claims.username, "admin");
        assert_eq!(claims.role, UserRole::Admin);
    }

    #[test]
    fn argon2_hash_and_verify_roundtrip() {
        let h = hash_password("secret-123").unwrap();
        assert!(verify_password("secret-123", &h));
        assert!(!verify_password("wrong", &h));
    }
}
