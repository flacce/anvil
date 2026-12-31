use chrono::{DateTime, Utc};
use ci_common::{AppError, AppResult, SshAuthType, SshTarget, UpsertSshTargetRequest};
use sqlx::Row;
use uuid::Uuid;

use crate::crypto::{decrypt_secret, encrypt_secret, secret_fingerprint};
use crate::db::Storage;

/// Decrypted SSH credentials kept strictly in server/runner memory (never serialized to API).
#[derive(Debug, Clone)]
pub struct SshTargetSecret {
    pub auth_type: SshAuthType,
    pub password: Option<String>,
    pub private_key: Option<String>,
    pub key_passphrase: Option<String>,
    pub key_path: Option<String>,
}

/// Validates SSH target request fields before verification or persistence.
pub fn validate_ssh_request(req: &UpsertSshTargetRequest, require_secret: bool) -> AppResult<()> {
    let name = req.name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(AppError::BadRequest("SSH 目标名称不能为空且不超过 64 字符".into()));
    }
    let host = req.host.trim();
    if host.is_empty()
        || host.len() > 253
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
    {
        return Err(AppError::BadRequest("主机地址格式不合法（仅允许域名、IPv4 或 IPv6）".into()));
    }
    if req.port == 0 {
        return Err(AppError::BadRequest("端口必须在 1-65535 之间".into()));
    }
    let user = req.username.trim();
    if user.is_empty()
        || user.len() > 64
        || !user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AppError::BadRequest("用户名格式不合法".into()));
    }
    if req.remote_dir.contains(['\n', '\r']) {
        return Err(AppError::BadRequest("远程目录不能包含换行符".into()));
    }
    if require_secret {
        match req.auth_type {
            SshAuthType::Password => {
                let has_pw = req.password.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
                if !has_pw {
                    return Err(AppError::BadRequest("请输入 SSH 登录密码".into()));
                }
            }
            SshAuthType::PrivateKey => {
                let key = req.private_key.as_deref().map(str::trim).unwrap_or("");
                if key.is_empty() {
                    return Err(AppError::BadRequest("请粘贴 SSH 私钥内容".into()));
                }
                if !key.contains("PRIVATE KEY") {
                    return Err(AppError::BadRequest(
                        "私钥格式无效（需包含 BEGIN ... PRIVATE KEY 头）".into(),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn row_to_target(row: &sqlx::sqlite::SqliteRow) -> AppResult<SshTarget> {
    let id_str: String = row.get("id");
    let created_str: String = row.get("created_at");
    let auth_raw: String = row.try_get("auth_type").unwrap_or_else(|_| "password".into());
    let secret_enc: Option<String> = row.try_get("secret_enc").unwrap_or(None);
    let secret_hint: String = row.try_get("secret_hint").unwrap_or_default();
    let key_path: Option<String> = row.try_get("key_path").unwrap_or(None);
    let has_secret = secret_enc.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
    let hint = if !secret_hint.is_empty() {
        secret_hint
    } else if has_secret {
        "已加密".into()
    } else if let Some(ref kp) = key_path.as_deref().filter(|s| !s.trim().is_empty()) {
        format!("旧版路径: {kp}")
    } else {
        "未配置凭据".into()
    };

    Ok(SshTarget {
        id: Uuid::parse_str(&id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        name: row.get("name"),
        host: row.get("host"),
        port: row.get::<i64, _>("port") as u16,
        username: row.get("username"),
        auth_type: SshAuthType::from_db(&auth_raw),
        has_secret,
        secret_hint: hint,
        key_path,
        remote_dir: row.get("remote_dir"),
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

impl Storage {
    pub async fn create_ssh_target(&self, req: &UpsertSshTargetRequest) -> AppResult<SshTarget> {
        validate_ssh_request(req, true)?;
        let master_key = self.get_or_create_ssh_master_key().await?;

        let (secret_enc, passphrase_enc, secret_hint) = match req.auth_type {
            SshAuthType::Password => {
                let pw = req.password.as_deref().unwrap_or("");
                let enc = encrypt_secret(&master_key, pw)?;
                (Some(enc), None, "已加密密码 (AES-256-GCM)".to_string())
            }
            SshAuthType::PrivateKey => {
                let pk = req.private_key.as_deref().map(str::trim).unwrap_or("");
                let enc = encrypt_secret(&master_key, pk)?;
                let pp_enc = match req.key_passphrase.as_deref().filter(|s| !s.is_empty()) {
                    Some(pp) => Some(encrypt_secret(&master_key, pp)?),
                    None => None,
                };
                let fp = secret_fingerprint(pk);
                let hint = if pp_enc.is_some() {
                    format!("已加密私钥 · sha256:{fp} (含口令)")
                } else {
                    format!("已加密私钥 · sha256:{fp}")
                };
                (Some(enc), pp_enc, hint)
            }
        };

        let id = Uuid::new_v4();
        let now = Utc::now();
        sqlx::query(
            "INSERT INTO ssh_targets(id, name, host, port, username, auth_type, secret_enc, passphrase_enc, secret_hint, key_path, remote_dir, created_at)
             VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(req.name.trim())
        .bind(req.host.trim())
        .bind(req.port as i64)
        .bind(req.username.trim())
        .bind(req.auth_type.as_str())
        .bind(secret_enc)
        .bind(passphrase_enc)
        .bind(secret_hint)
        .bind(Option::<String>::None)
        .bind(req.remote_dir.trim())
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Conflict(format!("create ssh target failed: {e}")))?;

        self.get_ssh_target(id)
            .await?
            .ok_or_else(|| AppError::Internal("ssh target missing".into()))
    }

    pub async fn get_ssh_target(&self, id: Uuid) -> AppResult<Option<SshTarget>> {
        let row = sqlx::query("SELECT * FROM ssh_targets WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_target).transpose()
    }

    pub async fn get_ssh_target_with_secret(
        &self,
        id: Uuid,
    ) -> AppResult<Option<(SshTarget, SshTargetSecret)>> {
        let row = sqlx::query("SELECT * FROM ssh_targets WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        let Some(row) = row else {
            return Ok(None);
        };
        let target = row_to_target(&row)?;
        let secret_enc: Option<String> = row.try_get("secret_enc").unwrap_or(None);
        let passphrase_enc: Option<String> = row.try_get("passphrase_enc").unwrap_or(None);

        let master_key = self.get_or_create_ssh_master_key().await?;
        let (password, private_key) = match (target.auth_type, secret_enc) {
            (SshAuthType::Password, Some(enc)) if !enc.is_empty() => {
                (Some(decrypt_secret(&master_key, &enc)?), None)
            }
            (SshAuthType::PrivateKey, Some(enc)) if !enc.is_empty() => {
                (None, Some(decrypt_secret(&master_key, &enc)?))
            }
            _ => (None, None),
        };
        let key_passphrase = match passphrase_enc {
            Some(enc) if !enc.is_empty() => Some(decrypt_secret(&master_key, &enc)?),
            _ => None,
        };

        let secret = SshTargetSecret {
            auth_type: target.auth_type,
            password,
            private_key,
            key_passphrase,
            key_path: target.key_path.clone(),
        };
        Ok(Some((target, secret)))
    }

    pub async fn list_ssh_targets(&self) -> AppResult<Vec<SshTarget>> {
        let rows = sqlx::query("SELECT * FROM ssh_targets ORDER BY name ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        rows.iter().map(row_to_target).collect()
    }

    pub async fn delete_ssh_target(&self, id: Uuid) -> AppResult<()> {
        sqlx::query("DELETE FROM ssh_targets WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }
}
