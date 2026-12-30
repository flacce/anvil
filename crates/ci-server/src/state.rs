use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::response::{IntoResponse, Response};
use ci_common::{AppError, RbacRole, UserRole};
use ci_realtime::BuildHub;
use ci_runner::BuildRunner;
use ci_storage::{Claims, JwtService, Storage};
use http::StatusCode;

pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let q = map.entry(key.to_string()).or_default();
        while let Some(&front) = q.front() {
            if now.duration_since(front) >= self.window {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= self.max_requests {
            false
        } else {
            q.push_back(now);
            true
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub storage: Storage,
    pub jwt: JwtService,
    pub hub: Arc<BuildHub>,
    pub runner: BuildRunner,
    pub started_at: Instant,
    pub auth_limiter: Arc<RateLimiter>,
    pub gitlab_token: Option<String>,
}

impl AppState {
    pub async fn can_build_job(&self, claims: &Claims, job_name: &str) -> bool {
        if claims.role == UserRole::Admin {
            return true;
        }
        let roles: Vec<RbacRole> = self.storage.list_rbac_roles().await.unwrap_or_default();
        roles.iter().any(|r| {
            r.can_build
                && claims.access_roles.iter().any(|u| u == &r.name)
                && r.matches_job(job_name)
        })
    }

    pub async fn can_view_job(&self, claims: &Claims, job_name: &str) -> bool {
        if claims.role == UserRole::Admin {
            return true;
        }
        let roles: Vec<RbacRole> = self.storage.list_rbac_roles().await.unwrap_or_default();
        roles.iter().any(|r| {
            claims.access_roles.iter().any(|u| u == &r.name) && r.matches_job(job_name)
        })
    }
}

pub struct ApiError(pub AppError);

impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        Self(err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.status_code())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(self.0.to_response())).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
