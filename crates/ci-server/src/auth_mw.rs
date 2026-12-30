use axum::extract::FromRequestParts;
use ci_common::{AppError, UserRole};
use ci_storage::Claims;
use http::header::AUTHORIZATION;
use http::request::Parts;

use crate::state::{ApiError, AppState};

pub struct AuthUser(pub Claims);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let bearer = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
            .map(|s| s.trim().to_string());

        let token = bearer.or_else(|| extract_query_token(parts.uri.query()));
        let Some(token) = token else {
            return Err(ApiError(AppError::Unauthorized("缺少认证令牌".into())));
        };
        let claims = state.jwt.verify(&token)?;
        Ok(AuthUser(claims))
    }
}

pub fn require_admin(claims: &Claims) -> Result<(), ApiError> {
    if claims.role == UserRole::Admin {
        Ok(())
    } else {
        Err(ApiError(AppError::Forbidden("需要管理员权限".into())))
    }
}

fn extract_query_token(query: Option<&str>) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some(val) = pair.strip_prefix("token=")
            && !val.is_empty()
        {
            return Some(val.to_string());
        }
    }
    None
}
