use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::BuildStatus;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BuildEvent {
    BuildQueued {
        build_id: Uuid,
        job_id: Uuid,
        job_name: String,
        build_number: i64,
    },
    BuildStarted {
        build_id: Uuid,
        job_id: Uuid,
        job_name: String,
        build_number: i64,
    },
    BuildFinished {
        build_id: Uuid,
        job_id: Uuid,
        job_name: String,
        build_number: i64,
        status: BuildStatus,
        duration_ms: i64,
        exit_code: Option<i32>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LogEvent {
    Line {
        seq: usize,
        text: String,
    },
    Done {
        status: BuildStatus,
        exit_code: Option<i32>,
        duration_ms: i64,
    },
}
