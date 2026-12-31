use chrono::{DateTime, Utc};
use ci_common::{AppError, AppResult, Job, JobKind, UpsertJobRequest};
use sqlx::Row;
use uuid::Uuid;

use crate::db::Storage;

fn row_to_job(row: &sqlx::sqlite::SqliteRow) -> AppResult<Job> {
    let id_str: String = row.get("id");
    let kind_str: String = row.get("kind");
    let ssh_id: Option<String> = row.get("ssh_target_id");
    let params_json: String = row.get("params_json");
    let notify_ids_json: String = row
        .try_get("notify_channel_ids_json")
        .unwrap_or_else(|_| "[]".to_string());
    let created_str: String = row.get("created_at");
    let updated_str: String = row.get("updated_at");
    Ok(Job {
        id: Uuid::parse_str(&id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        name: row.get("name"),
        view_name: row.get("view_name"),
        description: row.get("description"),
        kind: JobKind::parse(&kind_str),
        enabled: row.get::<i64, _>("enabled") != 0,
        git_url: row.get("git_url"),
        git_branch: row.get("git_branch"),
        maven_args: row.get("maven_args"),
        shell_script: row.get("shell_script"),
        ssh_target_id: ssh_id.and_then(|s| Uuid::parse_str(&s).ok()),
        params: serde_json::from_str(&params_json).unwrap_or_default(),
        days_to_keep: row.get::<i64, _>("days_to_keep") as i32,
        num_to_keep: row.get::<i64, _>("num_to_keep") as i32,
        timeout_secs: row.get::<i64, _>("timeout_secs") as u64,
        wx_notify: row.get::<i64, _>("wx_notify") != 0,
        wx_webhook: row.get("wx_webhook"),
        notify_channel_ids: serde_json::from_str(&notify_ids_json).unwrap_or_default(),
        last_build_number: row.get("last_build_number"),
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        updated_at: DateTime::parse_from_rfc3339(&updated_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

impl Storage {
    pub async fn create_job(&self, req: &UpsertJobRequest) -> AppResult<Job> {
        let name = req.name.trim();
        if name.is_empty() {
            return Err(AppError::Validation("任务名称不能为空".into()));
        }
        let now = Utc::now();
        let id = Uuid::new_v4();
        let params_json = serde_json::to_string(&req.params)?;
        let notify_ids_json = serde_json::to_string(&req.notify_channel_ids)?;
        sqlx::query(
            "INSERT INTO jobs(
                id, name, view_name, description, kind, enabled, git_url, git_branch,
                maven_args, shell_script, ssh_target_id, params_json,
                days_to_keep, num_to_keep, timeout_secs, wx_notify, wx_webhook,
                notify_channel_ids_json, last_build_number, created_at, updated_at
             ) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)",
        )
        .bind(id.to_string())
        .bind(name)
        .bind(req.view_name.trim())
        .bind(&req.description)
        .bind(req.kind.as_str())
        .bind(if req.enabled { 1i64 } else { 0i64 })
        .bind(req.git_url.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(req.git_branch.trim())
        .bind(req.maven_args.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(&req.shell_script)
        .bind(req.ssh_target_id.map(|u| u.to_string()))
        .bind(params_json)
        .bind(req.days_to_keep as i64)
        .bind(req.num_to_keep as i64)
        .bind(req.timeout_secs as i64)
        .bind(if req.wx_notify { 1i64 } else { 0i64 })
        .bind(req.wx_webhook.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(notify_ids_json)
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Conflict(format!("create job failed: {e}")))?;

        self.get_job(id)
            .await?
            .ok_or_else(|| AppError::Internal("job missing after create".into()))
    }

    pub async fn update_job(&self, id: Uuid, req: &UpsertJobRequest) -> AppResult<Job> {
        let now = Utc::now();
        let params_json = serde_json::to_string(&req.params)?;
        let notify_ids_json = serde_json::to_string(&req.notify_channel_ids)?;
        let res = sqlx::query(
            "UPDATE jobs SET
                name = ?, view_name = ?, description = ?, kind = ?, enabled = ?,
                git_url = ?, git_branch = ?, maven_args = ?, shell_script = ?,
                ssh_target_id = ?, params_json = ?, days_to_keep = ?, num_to_keep = ?,
                timeout_secs = ?, wx_notify = ?, wx_webhook = ?, notify_channel_ids_json = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(req.name.trim())
        .bind(req.view_name.trim())
        .bind(&req.description)
        .bind(req.kind.as_str())
        .bind(if req.enabled { 1i64 } else { 0i64 })
        .bind(req.git_url.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(req.git_branch.trim())
        .bind(req.maven_args.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(&req.shell_script)
        .bind(req.ssh_target_id.map(|u| u.to_string()))
        .bind(params_json)
        .bind(req.days_to_keep as i64)
        .bind(req.num_to_keep as i64)
        .bind(req.timeout_secs as i64)
        .bind(if req.wx_notify { 1i64 } else { 0i64 })
        .bind(req.wx_webhook.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(notify_ids_json)
        .bind(now.to_rfc3339())
        .bind(id.to_string())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
        if res.rows_affected() == 0 {
            return Err(AppError::NotFound("任务不存在".into()));
        }
        self.get_job(id)
            .await?
            .ok_or_else(|| AppError::NotFound("任务不存在".into()))
    }

    pub async fn get_job(&self, id: Uuid) -> AppResult<Option<Job>> {
        let row = sqlx::query("SELECT * FROM jobs WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_job).transpose()
    }

    pub async fn get_job_by_name(&self, name: &str) -> AppResult<Option<Job>> {
        let row = sqlx::query("SELECT * FROM jobs WHERE name = ?")
            .bind(name.trim())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_job).transpose()
    }

    pub async fn list_jobs(&self) -> AppResult<Vec<Job>> {
        let rows = sqlx::query("SELECT * FROM jobs ORDER BY view_name ASC, name ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        rows.iter().map(row_to_job).collect()
    }

    pub async fn delete_job(&self, id: Uuid) -> AppResult<()> {
        sqlx::query("DELETE FROM jobs WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn rename_view(&self, from: &str, to: &str) -> AppResult<u64> {
        let from = from.trim();
        let to = to.trim();
        if from.is_empty() || to.is_empty() {
            return Err(AppError::Validation("视图名称不能为空".into()));
        }
        let now = Utc::now().to_rfc3339();
        let rows = sqlx::query("SELECT id, view_name FROM jobs")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        let mut updated = 0u64;
        for row in rows {
            let id: String = row.get("id");
            let raw: String = row.get("view_name");
            let mut views = ci_common::parse_job_views(&raw);
            let mut changed = false;
            for v in &mut views {
                if v == from {
                    *v = to.to_string();
                    changed = true;
                }
            }
            if changed {
                let next = ci_common::format_job_views(&views);
                let res = sqlx::query("UPDATE jobs SET view_name = ?, updated_at = ? WHERE id = ?")
                    .bind(&next)
                    .bind(&now)
                    .bind(&id)
                    .execute(&self.pool)
                    .await
                    .map_err(|e| AppError::Storage(e.to_string()))?;
                updated += res.rows_affected();
            }
        }
        Ok(updated)
    }

    pub async fn batch_update_job_view(
        &self,
        job_ids: &[Uuid],
        view_name: &str,
        append: bool,
    ) -> AppResult<u64> {
        let view_name = view_name.trim();
        if view_name.is_empty() {
            return Err(AppError::Validation("视图名称不能为空".into()));
        }
        let now = Utc::now().to_rfc3339();
        let mut updated = 0u64;
        for id in job_ids {
            let next = if append {
                let existing: Option<String> =
                    sqlx::query_scalar("SELECT view_name FROM jobs WHERE id = ?")
                        .bind(id.to_string())
                        .fetch_optional(&self.pool)
                        .await
                        .map_err(|e| AppError::Storage(e.to_string()))?;
                let mut views = existing
                    .as_deref()
                    .map(ci_common::parse_job_views)
                    .unwrap_or_default();
                for v in ci_common::parse_job_views(view_name) {
                    if !views.iter().any(|x| x == &v) {
                        views.push(v);
                    }
                }
                ci_common::format_job_views(&views)
            } else {
                ci_common::format_job_views(&ci_common::parse_job_views(view_name))
            };
            let res = sqlx::query("UPDATE jobs SET view_name = ?, updated_at = ? WHERE id = ?")
                .bind(&next)
                .bind(&now)
                .bind(id.to_string())
                .execute(&self.pool)
                .await
                .map_err(|e| AppError::Storage(e.to_string()))?;
            updated += res.rows_affected();
        }
        Ok(updated)
    }

    pub async fn next_build_number(&self, job_id: Uuid) -> AppResult<i64> {
        let num: i64 = sqlx::query_scalar(
            "UPDATE jobs SET last_build_number = last_build_number + 1 WHERE id = ? RETURNING last_build_number",
        )
        .bind(job_id.to_string())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(num)
    }
}
