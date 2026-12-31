use std::str::FromStr;

use ci_common::{AppError, AppResult, GitAuthConfig, RbacRole, UserRole, WeChatConfig};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;

use crate::auth::{generate_hex_secret, generate_random_password, hash_password};

#[derive(Clone)]
pub struct Storage {
    pub(crate) pool: SqlitePool,
}

impl Storage {
    pub async fn open(db_path: &str) -> AppResult<Self> {
        let url = if db_path == ":memory:" {
            "sqlite::memory:".to_string()
        } else {
            format!("sqlite:{db_path}")
        };

        let opts = SqliteConnectOptions::from_str(&url)
            .map_err(|e| AppError::Storage(format!("invalid sqlite path: {e}")))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .map_err(|e| AppError::Storage(format!("sqlite connect failed: {e}")))?;

        let storage = Self { pool };
        storage.init_schema().await?;
        storage.seed_default_rbac_roles().await?;
        Ok(storage)
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    async fn init_schema(&self) -> AppResult<()> {
        let statements = [
            "CREATE TABLE IF NOT EXISTS app_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            )",
            "CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                username TEXT UNIQUE NOT NULL,
                password_hash TEXT NOT NULL,
                role TEXT NOT NULL,
                access_roles_json TEXT NOT NULL DEFAULT '[]',
                disabled INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            "CREATE TABLE IF NOT EXISTS rbac_roles (
                name TEXT PRIMARY KEY,
                job_pattern TEXT NOT NULL,
                can_build INTEGER NOT NULL DEFAULT 1,
                can_edit INTEGER NOT NULL DEFAULT 0,
                can_cancel INTEGER NOT NULL DEFAULT 1
            )",
            "CREATE TABLE IF NOT EXISTS ssh_targets (
                id TEXT PRIMARY KEY,
                name TEXT UNIQUE NOT NULL,
                host TEXT NOT NULL,
                port INTEGER NOT NULL DEFAULT 22,
                username TEXT NOT NULL DEFAULT 'root',
                auth_type TEXT NOT NULL DEFAULT 'password',
                secret_enc TEXT,
                passphrase_enc TEXT,
                secret_hint TEXT NOT NULL DEFAULT '',
                key_path TEXT,
                remote_dir TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            )",
            "CREATE TABLE IF NOT EXISTS notify_channels (
                id TEXT PRIMARY KEY,
                name TEXT UNIQUE NOT NULL,
                kind TEXT NOT NULL DEFAULT 'wechat',
                webhook_url TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                is_default INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            "CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                name TEXT UNIQUE NOT NULL,
                view_name TEXT NOT NULL DEFAULT 'all',
                description TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL DEFAULT 'shell',
                enabled INTEGER NOT NULL DEFAULT 1,
                git_url TEXT,
                git_branch TEXT NOT NULL DEFAULT 'dev',
                maven_args TEXT,
                shell_script TEXT NOT NULL,
                ssh_target_id TEXT,
                params_json TEXT NOT NULL DEFAULT '[]',
                days_to_keep INTEGER NOT NULL DEFAULT 7,
                num_to_keep INTEGER NOT NULL DEFAULT 10,
                timeout_secs INTEGER NOT NULL DEFAULT 1800,
                wx_notify INTEGER NOT NULL DEFAULT 1,
                wx_webhook TEXT,
                notify_channel_ids_json TEXT NOT NULL DEFAULT '[]',
                last_build_number INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
            "CREATE TABLE IF NOT EXISTS builds (
                id TEXT PRIMARY KEY,
                job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                job_name TEXT NOT NULL,
                build_number INTEGER NOT NULL,
                status TEXT NOT NULL,
                triggered_by TEXT NOT NULL,
                trigger_source TEXT NOT NULL DEFAULT 'manual',
                git_branch TEXT,
                git_commit TEXT,
                git_message TEXT,
                params_json TEXT NOT NULL DEFAULT '{}',
                exit_code INTEGER,
                log_path TEXT NOT NULL,
                started_at TEXT,
                finished_at TEXT,
                duration_ms INTEGER,
                created_at TEXT NOT NULL
            )",
            "CREATE INDEX IF NOT EXISTS idx_builds_job_num ON builds(job_id, build_number DESC)",
            "CREATE INDEX IF NOT EXISTS idx_builds_created ON builds(created_at DESC)",
        ];

        for sql in statements {
            sqlx::query(sql)
                .execute(&self.pool)
                .await
                .map_err(|e| AppError::Storage(format!("schema init failed: {e}")))?;
        }
        // Seamless migrations for existing databases.
        let migrations = [
            "ALTER TABLE jobs ADD COLUMN notify_channel_ids_json TEXT NOT NULL DEFAULT '[]'",
            "ALTER TABLE ssh_targets ADD COLUMN auth_type TEXT NOT NULL DEFAULT 'password'",
            "ALTER TABLE ssh_targets ADD COLUMN secret_enc TEXT",
            "ALTER TABLE ssh_targets ADD COLUMN passphrase_enc TEXT",
            "ALTER TABLE ssh_targets ADD COLUMN secret_hint TEXT NOT NULL DEFAULT ''",
        ];
        for sql in migrations {
            let _ = sqlx::query(sql).execute(&self.pool).await;
        }
        Ok(())
    }

    async fn seed_default_rbac_roles(&self) -> AppResult<()> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rbac_roles")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        if count > 0 {
            return Ok(());
        }
        let defaults = [
            RbacRole {
                name: "admin".into(),
                job_pattern: ".*".into(),
                can_build: true,
                can_edit: true,
                can_cancel: true,
            },
            RbacRole {
                name: "全部".into(),
                job_pattern: ".*".into(),
                can_build: true,
                can_edit: false,
                can_cancel: true,
            },
            RbacRole {
                name: "backend".into(),
                job_pattern: "^(api|svc|backend|gateway|module)-.*".into(),
                can_build: true,
                can_edit: false,
                can_cancel: true,
            },
            RbacRole {
                name: "frontend".into(),
                job_pattern: ".*(web|website|app|h5|ui).*".into(),
                can_build: true,
                can_edit: false,
                can_cancel: true,
            },
            RbacRole {
                name: "ops".into(),
                job_pattern: "^(ops|util|job)-.*".into(),
                can_build: true,
                can_edit: false,
                can_cancel: true,
            },
        ];
        for r in defaults {
            self.upsert_rbac_role(&r).await?;
        }
        Ok(())
    }

    pub async fn get_meta(&self, key: &str) -> AppResult<Option<String>> {
        sqlx::query_scalar("SELECT value FROM app_meta WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))
    }

    pub async fn set_meta(&self, key: &str, value: &str) -> AppResult<()> {
        sqlx::query("INSERT INTO app_meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(key)
            .bind(value)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn get_or_create_jwt_secret(&self, override_secret: Option<&str>) -> AppResult<String> {
        if let Some(s) = override_secret.filter(|v| v.len() >= 16) {
            return Ok(s.to_string());
        }
        if let Some(existing) = self.get_meta("jwt_secret").await? {
            return Ok(existing);
        }
        let generated = generate_hex_secret(32);
        self.set_meta("jwt_secret", &generated).await?;
        Ok(generated)
    }

    /// Returns a 32-byte AES-256-GCM master key for encrypting stored SSH credentials.
    /// Uses `ANVIL_SSH_SECRET` env var when set, otherwise persists a random key in `app_meta`.
    pub async fn get_or_create_ssh_master_key(&self) -> AppResult<[u8; 32]> {
        if let Ok(env_secret) = std::env::var("ANVIL_SSH_SECRET") {
            let trimmed = env_secret.trim();
            if trimmed.len() >= 16 {
                return Ok(crate::crypto::derive_key_from_passphrase(trimmed));
            }
        }
        if let Some(existing) = self.get_meta("ssh_master_key").await? {
            if let Ok(raw) = hex::decode(existing.trim()) {
                if raw.len() == 32 {
                    let mut out = [0u8; 32];
                    out.copy_from_slice(&raw);
                    return Ok(out);
                }
            }
        }
        let generated = generate_hex_secret(32);
        self.set_meta("ssh_master_key", &generated).await?;
        let raw = hex::decode(&generated)
            .map_err(|e| AppError::Internal(format!("invalid generated key hex: {e}")))?;
        let mut out = [0u8; 32];
        out.copy_from_slice(&raw);
        Ok(out)
    }

    pub async fn get_wechat_config(&self) -> AppResult<WeChatConfig> {
        match self.get_meta("wechat_config").await? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
            None => Ok(WeChatConfig::default()),
        }
    }

    pub async fn set_wechat_config(&self, cfg: &WeChatConfig) -> AppResult<()> {
        let raw = serde_json::to_string(cfg)?;
        self.set_meta("wechat_config", &raw).await
    }

    pub async fn get_git_auth_config(&self) -> AppResult<GitAuthConfig> {
        match self.get_meta("git_auth_config").await? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
            None => Ok(GitAuthConfig::default()),
        }
    }

    pub async fn set_git_auth_config(&self, cfg: &GitAuthConfig) -> AppResult<()> {
        let raw = serde_json::to_string(cfg)?;
        self.set_meta("git_auth_config", &raw).await
    }

    pub async fn seed_default_admin(
        &self,
        username: &str,
        password: Option<&str>,
    ) -> AppResult<Option<String>> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        if count > 0 {
            return Ok(None);
        }
        let (pw, generated) = match password.filter(|p| !p.is_empty()) {
            Some(p) => (p.to_string(), false),
            None => (generate_random_password(20), true),
        };
        let hash = hash_password(&pw)?;
        self.create_user_raw(username, &hash, UserRole::Admin, &["admin".to_string()])
            .await?;
        Ok(if generated { Some(pw) } else { None })
    }
}
