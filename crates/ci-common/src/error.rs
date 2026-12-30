//! Unified error types and HTTP status mapping (inspired by `velvet-common`).

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u16)]
pub enum HttpStatus {
    Ok = 200,
    Created = 201,
    NoContent = 204,
    BadRequest = 400,
    Unauthorized = 401,
    Forbidden = 403,
    NotFound = 404,
    Conflict = 409,
    UnprocessableEntity = 422,
    TooManyRequests = 429,
    InternalServerError = 500,
    BadGateway = 502,
    GatewayTimeout = 504,
}

impl HttpStatus {
    #[inline]
    pub const fn as_u16(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    RateLimited(String),
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Runner(String),
    #[error("{0}")]
    Upstream(String),
    #[error("{0}")]
    Timeout(String),
    #[error("{0}")]
    Internal(String),
}

impl AppError {
    #[inline]
    pub const fn http_status(&self) -> HttpStatus {
        match self {
            Self::BadRequest(_) => HttpStatus::BadRequest,
            Self::Unauthorized(_) => HttpStatus::Unauthorized,
            Self::Forbidden(_) => HttpStatus::Forbidden,
            Self::NotFound(_) => HttpStatus::NotFound,
            Self::Conflict(_) => HttpStatus::Conflict,
            Self::Validation(_) => HttpStatus::UnprocessableEntity,
            Self::RateLimited(_) => HttpStatus::TooManyRequests,
            Self::Storage(_) | Self::Internal(_) => HttpStatus::InternalServerError,
            Self::Runner(_) | Self::Upstream(_) => HttpStatus::BadGateway,
            Self::Timeout(_) => HttpStatus::GatewayTimeout,
        }
    }

    #[inline]
    pub const fn status_code(&self) -> u16 {
        self.http_status().as_u16()
    }

    #[inline]
    pub const fn error_code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "BAD_REQUEST",
            Self::Unauthorized(_) => "UNAUTHORIZED",
            Self::Forbidden(_) => "FORBIDDEN",
            Self::NotFound(_) => "NOT_FOUND",
            Self::Conflict(_) => "CONFLICT",
            Self::Validation(_) => "VALIDATION_ERROR",
            Self::RateLimited(_) => "RATE_LIMITED",
            Self::Storage(_) => "STORAGE_ERROR",
            Self::Runner(_) => "RUNNER_ERROR",
            Self::Upstream(_) => "UPSTREAM_ERROR",
            Self::Timeout(_) => "TIMEOUT",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    pub fn to_response(&self) -> ErrorResponse {
        ErrorResponse {
            code: self.error_code().to_string(),
            message: self.to_string(),
            status: self.status_code(),
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        Self::Internal(err.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        Self::BadRequest(format!("invalid JSON: {err}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErrorResponse {
    pub code: String,
    pub message: String,
    pub status: u16,
}
