pub mod dto;
pub mod error;
pub mod models;
pub mod ws;

pub use dto::*;
pub use error::{AppError, AppResult, ErrorResponse, HttpStatus};
pub use models::*;
pub use ws::*;

pub const APP_NAME: &str = "anvil";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_JWT_TTL_SECS: i64 = 7 * 24 * 60 * 60;
pub const DEFAULT_MAX_EXECUTORS: usize = 4;
