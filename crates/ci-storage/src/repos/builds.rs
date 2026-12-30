use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use ci_common::{AppError, AppResult, Build, BuildStatus};
use sqlx::Row;
use uuid::Uuid;

use crate::db::Storage;

fn parse_dt(s: Option<String>) -> Option<DateTime<Utc>> {
    s.and_then(|v| DateTime::parse_from_rfc3339(&v).ok().map(|d| d.with_timezone(&Utc)))
}

fn row_to_build(row: &sqlx::sqlite::SqliteRow) -> AppResult<Build> {
    let id_str: String = row.get("id");
    let job_id_str: String = row.get("job_id");
    let status_str: String = row.get("status");
    let params_json: String = row.get("params_json");
    let created_str: String = row.get("created_at");
    Ok(Build {
        id: Uuid::parse_str(&id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        job_id: Uuid::parse_str(&job_id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        job_name: row.get("job_name"),
        build_number: row.get("build_number"),
        status: BuildStatus::parse(&status_str),
        triggered_by: row.get("triggered_by"),
        trigger_source: row.get("trigger_source"),
        git_branch: row.get("git_branch"),
        git_commit: row.get("git_commit"),
        git_message: row.get("git_message"),
        params: serde_json::from_str(&params_json).unwrap_or_default(),
        exit_code: row.get::<Option<i64>, _>("exit_code").map(|v| v as i32),
        log_path: row.get("log_path"),
        started_at: parse_dt(row.get("started_at")),
        finished_at: parse_dt(row.get("finished_at")),
        duration_ms: row.get("duration_ms"),
        created_at: parse_dt(Some(created_str)).unwrap_or_else(Utc::now),
    })
}

impl Storage {
    pub async fn create_build(
        &self,
        job_id: Uuid,
        job_name: &str,
        build_number: i64,
        triggered_by: &str,
        trigger_source: &str,
        git_branch: Option<&str>,
        params: &BTreeMap<String, String>,
        log_path: &str,
    ) -> AppResult<Build> {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let params_json = serde_json::to_string(params)?;
        sqlx::query(
            "INSERT INTO builds(
                id, job_id, job_name, build_number, status, triggered_by, trigger_source,
                git_branch, params_json, log_path, created_at
             ) VALUES(?, ?, ?, ?, 'queued', ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(job_id.to_string())
        .bind(job_name)
        .bind(build_number)
        .bind(triggered_by)
        .bind(trigger_source)
        .bind(git_branch)
        .bind(params_json)
        .bind(log_path)
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;

        self.get_build(id)
            .await?
            .ok_or_else(|| AppError::Internal("build missing after create".into()))
    }

    pub async fn mark_build_started(&self, build_id: Uuid) -> AppResult<()> {
        let now = Utc::now();
        sqlx::query("UPDATE builds SET status = 'running', started_at = ? WHERE id = ?")
            .bind(now.to_rfc3339())
            .bind(build_id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn update_build_git_info(
        &self,
        build_id: Uuid,
        branch: Option<&str>,
        commit: Option<&str>,
        message: Option<&str>,
    ) -> AppResult<()> {
        sqlx::query("UPDATE builds SET git_branch = ?, git_commit = ?, git_message = ? WHERE id = ?")
            .bind(branch)
            .bind(commit)
            .bind(message)
            .bind(build_id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn mark_build_finished(
        &self,
        build_id: Uuid,
        status: BuildStatus,
        exit_code: Option<i32>,
        duration_ms: i64,
    ) -> AppResult<()> {
        let now = Utc::now();
        sqlx::query(
            "UPDATE builds SET status = ?, exit_code = ?, finished_at = ?, duration_ms = ? WHERE id = ?",
        )
        .bind(status.as_str())
        .bind(exit_code.map(|v| v as i64))
        .bind(now.to_rfc3339())
        .bind(duration_ms)
        .bind(build_id.to_string())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn get_build(&self, build_id: Uuid) -> AppResult<Option<Build>> {
        let row = sqlx::query("SELECT * FROM builds WHERE id = ?")
            .bind(build_id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_build).transpose()
    }

    pub async fn get_last_build_for_job(&self, job_id: Uuid) -> AppResult<Option<Build>> {
        let row = sqlx::query("SELECT * FROM builds WHERE job_id = ? ORDER BY build_number DESC LIMIT 1")
            .bind(job_id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_build).transpose()
    }

    pub async fn list_builds_for_job(&self, job_id: Uuid, limit: i64) -> AppResult<Vec<Build>> {
        let rows = sqlx::query("SELECT * FROM builds WHERE job_id = ? ORDER BY build_number DESC LIMIT ?")
            .bind(job_id.to_string())
            .bind(limit.clamp(1, 200))
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        rows.iter().map(row_to_build).collect()
    }

    pub async fn list_recent_builds(&self, limit: i64) -> AppResult<Vec<Build>> {
        let rows = sqlx::query("SELECT * FROM builds ORDER BY created_at DESC LIMIT ?")
            .bind(limit.clamp(1, 200))
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        rows.iter().map(row_to_build).collect()
    }

    /// Applies Jenkins-style build discarder (`num_to_keep`, `days_to_keep`) and returns deleted log paths.
    pub async fn prune_builds_for_job(
        &self,
        job_id: Uuid,
        num_to_keep: i32,
        days_to_keep: i32,
    ) -> AppResult<Vec<String>> {
        let builds = self.list_builds_for_job(job_id, 200).await?;
        let cutoff = Utc::now() - chrono::Duration::days(days_to_keep.max(1) as i64);
        let keep = num_to_keep.max(1) as usize;
        let mut removed_logs = Vec::new();
        for (idx, b) in builds.into_iter().enumerate() {
            if !b.status.is_terminal() {
                continue;
            }
            if idx >= keep || b.created_at < cutoff {
                sqlx::query("DELETE FROM builds WHERE id = ?")
                    .bind(b.id.to_string())
                    .execute(&self.pool)
                    .await
                    .map_err(|e| AppError::Storage(e.to_string()))?;
                removed_logs.push(b.log_path);
            }
        }
        Ok(removed_logs)
    }
}
