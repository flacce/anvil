use chrono::{DateTime, Utc};
use ci_common::{
    AppError, AppResult, CreateUserRequest, RbacRole, UpdateUserRequest, User, UserRole,
};
use sqlx::Row;
use uuid::Uuid;

use crate::auth::hash_password;
use crate::db::Storage;

fn row_to_user(row: &sqlx::sqlite::SqliteRow) -> AppResult<User> {
    let id_str: String = row.get("id");
    let role_str: String = row.get("role");
    let access_json: String = row.get("access_roles_json");
    let created_str: String = row.get("created_at");
    let updated_str: String = row.get("updated_at");
    Ok(User {
        id: Uuid::parse_str(&id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        username: row.get("username"),
        password_hash: row.get("password_hash"),
        role: UserRole::parse(&role_str),
        access_roles: serde_json::from_str(&access_json).unwrap_or_default(),
        disabled: row.get::<i64, _>("disabled") != 0,
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        updated_at: DateTime::parse_from_rfc3339(&updated_str)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

impl Storage {
    pub(crate) async fn create_user_raw(
        &self,
        username: &str,
        password_hash: &str,
        role: UserRole,
        access_roles: &[String],
    ) -> AppResult<User> {
        let now = Utc::now();
        let id = Uuid::new_v4();
        let access_json = serde_json::to_string(access_roles)?;
        sqlx::query(
            "INSERT INTO users(id, username, password_hash, role, access_roles_json, disabled, created_at, updated_at)
             VALUES(?, ?, ?, ?, ?, 0, ?, ?)",
        )
        .bind(id.to_string())
        .bind(username.trim())
        .bind(password_hash)
        .bind(role.as_str())
        .bind(access_json)
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Conflict(format!("create user failed: {e}")))?;

        Ok(User {
            id,
            username: username.trim().to_string(),
            password_hash: password_hash.to_string(),
            role,
            access_roles: access_roles.to_vec(),
            disabled: false,
            created_at: now,
            updated_at: now,
        })
    }

    pub async fn create_user(&self, req: &CreateUserRequest) -> AppResult<User> {
        if req.username.trim().is_empty() || req.password.len() < 6 {
            return Err(AppError::Validation("用户名不能为空且密码至少 6 位".into()));
        }
        let hash = hash_password(&req.password)?;
        self.create_user_raw(&req.username, &hash, req.role, &req.access_roles)
            .await
    }

    pub async fn upsert_admin_password(&self, username: &str, password: &str) -> AppResult<User> {
        let hash = hash_password(password)?;
        if let Some(existing) = self.get_user_by_username(username).await? {
            let now = Utc::now();
            sqlx::query("UPDATE users SET password_hash = ?, role = 'admin', disabled = 0, updated_at = ? WHERE id = ?")
                .bind(&hash)
                .bind(now.to_rfc3339())
                .bind(existing.id.to_string())
                .execute(&self.pool)
                .await
                .map_err(|e| AppError::Storage(e.to_string()))?;
            self.get_user_by_username(username)
                .await?
                .ok_or_else(|| AppError::NotFound("user missing after update".into()))
        } else {
            self.create_user_raw(username, &hash, UserRole::Admin, &["admin".to_string()])
                .await
        }
    }

    pub async fn get_user_by_username(&self, username: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE username = ?")
            .bind(username.trim())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_user).transpose()
    }

    pub async fn get_user(&self, id: Uuid) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        row.as_ref().map(row_to_user).transpose()
    }

    pub async fn list_users(&self) -> AppResult<Vec<User>> {
        let rows = sqlx::query("SELECT * FROM users ORDER BY username ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        rows.iter().map(row_to_user).collect()
    }

    pub async fn update_user(&self, id: Uuid, req: &UpdateUserRequest) -> AppResult<User> {
        let mut user = self
            .get_user(id)
            .await?
            .ok_or_else(|| AppError::NotFound("用户不存在".into()))?;
        if let Some(role) = req.role {
            user.role = role;
        }
        if let Some(ref roles) = req.access_roles {
            user.access_roles = roles.clone();
        }
        if let Some(disabled) = req.disabled {
            user.disabled = disabled;
        }
        if let Some(ref pw) = req.password.as_deref().filter(|s| !s.is_empty()) {
            user.password_hash = hash_password(pw)?;
        }
        let now = Utc::now();
        let access_json = serde_json::to_string(&user.access_roles)?;
        sqlx::query(
            "UPDATE users SET password_hash = ?, role = ?, access_roles_json = ?, disabled = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&user.password_hash)
        .bind(user.role.as_str())
        .bind(access_json)
        .bind(if user.disabled { 1i64 } else { 0i64 })
        .bind(now.to_rfc3339())
        .bind(id.to_string())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
        user.updated_at = now;
        Ok(user)
    }

    pub async fn delete_user(&self, id: Uuid) -> AppResult<()> {
        sqlx::query("DELETE FROM users WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn list_rbac_roles(&self) -> AppResult<Vec<RbacRole>> {
        let rows = sqlx::query("SELECT * FROM rbac_roles ORDER BY name ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(rows
            .into_iter()
            .map(|r| RbacRole {
                name: r.get("name"),
                job_pattern: r.get("job_pattern"),
                can_build: r.get::<i64, _>("can_build") != 0,
                can_edit: r.get::<i64, _>("can_edit") != 0,
                can_cancel: r.get::<i64, _>("can_cancel") != 0,
            })
            .collect())
    }

    pub async fn upsert_rbac_role(&self, role: &RbacRole) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO rbac_roles(name, job_pattern, can_build, can_edit, can_cancel)
             VALUES(?, ?, ?, ?, ?)
             ON CONFLICT(name) DO UPDATE SET
               job_pattern = excluded.job_pattern,
               can_build = excluded.can_build,
               can_edit = excluded.can_edit,
               can_cancel = excluded.can_cancel",
        )
        .bind(&role.name)
        .bind(&role.job_pattern)
        .bind(if role.can_build { 1i64 } else { 0i64 })
        .bind(if role.can_edit { 1i64 } else { 0i64 })
        .bind(if role.can_cancel { 1i64 } else { 0i64 })
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
        Ok(())
    }
}
