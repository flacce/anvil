use chrono::{DateTime, Utc};
use ci_common::{AppError, AppResult, SshTarget, UpsertSshTargetRequest};
use sqlx::Row;
use uuid::Uuid;

use crate::db::Storage;

fn row_to_target(row: &sqlx::sqlite::SqliteRow) -> AppResult<SshTarget> {
    let id_str: String = row.get("id");
    let created_str: String = row.get("created_at");
    Ok(SshTarget {
        id: Uuid::parse_str(&id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        name: row.get("name"),
        host: row.get("host"),
        port: row.get::<i64, _>("port") as u16,
        username: row.get("username"),
        key_path: row.get("key_path"),
        remote_dir: row.get("remote_dir"),
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

impl Storage {
    pub async fn create_ssh_target(&self, req: &UpsertSshTargetRequest) -> AppResult<SshTarget> {
        let id = Uuid::new_v4();
        let now = Utc::now();
        sqlx::query(
            "INSERT INTO ssh_targets(id, name, host, port, username, key_path, remote_dir, created_at)
             VALUES(?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(req.name.trim())
        .bind(req.host.trim())
        .bind(req.port as i64)
        .bind(req.username.trim())
        .bind(req.key_path.as_deref().filter(|s| !s.trim().is_empty()))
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
