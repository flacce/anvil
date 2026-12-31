use chrono::{DateTime, Utc};
use ci_common::{
    AppError, AppResult, NotifyChannel, NotifyChannelKind, UpsertNotifyChannelRequest,
};
use sqlx::Row;
use uuid::Uuid;

use crate::db::Storage;

fn row_to_channel(row: &sqlx::sqlite::SqliteRow) -> AppResult<NotifyChannel> {
    let id_str: String = row.get("id");
    let kind_str: String = row.get("kind");
    let created_str: String = row.get("created_at");
    let updated_str: String = row.get("updated_at");
    Ok(NotifyChannel {
        id: Uuid::parse_str(&id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        name: row.get("name"),
        kind: NotifyChannelKind::parse(&kind_str),
        webhook_url: row.get("webhook_url"),
        enabled: row.get::<i64, _>("enabled") != 0,
        is_default: row.get::<i64, _>("is_default") != 0,
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        updated_at: DateTime::parse_from_rfc3339(&updated_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

impl Storage {
    pub async fn list_notify_channels(&self) -> AppResult<Vec<NotifyChannel>> {
        let rows = sqlx::query(
            "SELECT * FROM notify_channels ORDER BY is_default DESC, name ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
        rows.iter().map(row_to_channel).collect()
    }

    pub async fn get_notify_channel(&self, id: Uuid) -> AppResult<Option<NotifyChannel>> {
        let row = sqlx::query("SELECT * FROM notify_channels WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_channel).transpose()
    }

    pub async fn create_notify_channel(
        &self,
        req: &UpsertNotifyChannelRequest,
    ) -> AppResult<NotifyChannel> {
        let name = req.name.trim();
        let url = req.webhook_url.trim();
        if name.is_empty() {
            return Err(AppError::Validation("渠道名称不能为空".into()));
        }
        if url.is_empty() {
            return Err(AppError::Validation("Webhook URL 不能为空".into()));
        }
        let now = Utc::now();
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO notify_channels(id, name, kind, webhook_url, enabled, is_default, created_at, updated_at)
             VALUES(?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(name)
        .bind(req.kind.as_str())
        .bind(url)
        .bind(if req.enabled { 1i64 } else { 0i64 })
        .bind(if req.is_default { 1i64 } else { 0i64 })
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Conflict(format!("create notify channel failed: {e}")))?;

        self.get_notify_channel(id)
            .await?
            .ok_or_else(|| AppError::Internal("notify channel missing after create".into()))
    }

    pub async fn update_notify_channel(
        &self,
        id: Uuid,
        req: &UpsertNotifyChannelRequest,
    ) -> AppResult<NotifyChannel> {
        let name = req.name.trim();
        let url = req.webhook_url.trim();
        if name.is_empty() {
            return Err(AppError::Validation("渠道名称不能为空".into()));
        }
        if url.is_empty() {
            return Err(AppError::Validation("Webhook URL 不能为空".into()));
        }
        let now = Utc::now();
        let res = sqlx::query(
            "UPDATE notify_channels SET
                name = ?, kind = ?, webhook_url = ?, enabled = ?, is_default = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(name)
        .bind(req.kind.as_str())
        .bind(url)
        .bind(if req.enabled { 1i64 } else { 0i64 })
        .bind(if req.is_default { 1i64 } else { 0i64 })
        .bind(now.to_rfc3339())
        .bind(id.to_string())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
        if res.rows_affected() == 0 {
            return Err(AppError::NotFound("通知渠道不存在".into()));
        }
        self.get_notify_channel(id)
            .await?
            .ok_or_else(|| AppError::NotFound("通知渠道不存在".into()))
    }

    pub async fn delete_notify_channel(&self, id: Uuid) -> AppResult<()> {
        sqlx::query("DELETE FROM notify_channels WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }
}
