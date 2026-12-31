use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::{Build, JobKind, JobParam, NotifyChannelKind, SshAuthType, UserRole};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub token: String,
    pub username: String,
    pub role: UserRole,
    pub access_roles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub password: String,
    pub role: UserRole,
    #[serde(default)]
    pub access_roles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateUserRequest {
    pub role: Option<UserRole>,
    pub access_roles: Option<Vec<String>>,
    pub disabled: Option<bool>,
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertJobRequest {
    pub name: String,
    #[serde(default = "default_view")]
    pub view_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_job_kind")]
    pub kind: JobKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub git_url: Option<String>,
    #[serde(default = "default_branch")]
    pub git_branch: String,
    pub maven_args: Option<String>,
    pub shell_script: String,
    pub ssh_target_id: Option<Uuid>,
    #[serde(default)]
    pub params: Vec<JobParam>,
    #[serde(default = "default_days_to_keep")]
    pub days_to_keep: i32,
    #[serde(default = "default_num_to_keep")]
    pub num_to_keep: i32,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default = "default_true")]
    pub wx_notify: bool,
    pub wx_webhook: Option<String>,
    #[serde(default)]
    pub notify_channel_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TriggerBuildRequest {
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    pub git_branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerBuildResponse {
    pub build: Build,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertSshTargetRequest {
    pub name: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    #[serde(default = "default_ssh_user")]
    pub username: String,
    #[serde(default)]
    pub auth_type: SshAuthType,
    /// Direct SSH password (encrypted at rest; never returned in API responses).
    #[serde(default)]
    pub password: Option<String>,
    /// Direct OpenSSH / PEM private key (encrypted at rest; never returned).
    #[serde(default)]
    pub private_key: Option<String>,
    /// Optional passphrase for encrypted private key (encrypted at rest).
    #[serde(default)]
    pub key_passphrase: Option<String>,
    /// Legacy optional path kept only for backward compatibility.
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub remote_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifySshTargetResponse {
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportJenkinsRequest {
    pub jenkins_home: String,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportJenkinsResponse {
    pub imported: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub name: String,
    pub version: String,
    pub uptime_secs: u64,
    pub active_builds: usize,
    pub queued_builds: usize,
    pub max_executors: usize,
    pub job_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitLabWebhookPayload {
    pub object_kind: Option<String>,
    #[serde(rename = "ref")]
    pub git_ref: Option<String>,
    pub project: Option<GitLabProject>,
    pub user_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitLabProject {
    pub git_http_url: Option<String>,
    pub git_ssh_url: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertNotifyChannelRequest {
    pub name: String,
    #[serde(default = "default_notify_kind")]
    pub kind: NotifyChannelKind,
    pub webhook_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameViewRequest {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchViewRequest {
    pub job_ids: Vec<Uuid>,
    pub view_name: String,
    /// When true, append `view_name` to each job's existing views instead of replacing them.
    #[serde(default)]
    pub append: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitAuthStatus {
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub has_token: bool,
    #[serde(default)]
    pub matched_jobs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateGitAuthRequest {
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub username: String,
    /// Leave empty to keep existing stored token.
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub clear_token: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitAuthVerifyRequest {
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub username: String,
    /// Leave empty to verify using the currently stored token.
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub test_repo_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitAuthVerifyResponse {
    pub ok: bool,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub message: String,
}

fn default_notify_kind() -> NotifyChannelKind {
    NotifyChannelKind::Wechat
}

fn default_view() -> String {
    "all".to_string()
}
fn default_job_kind() -> JobKind {
    JobKind::Shell
}
fn default_true() -> bool {
    true
}
fn default_branch() -> String {
    "dev".to_string()
}
fn default_days_to_keep() -> i32 {
    7
}
fn default_num_to_keep() -> i32 {
    10
}
fn default_timeout_secs() -> u64 {
    1800
}
fn default_ssh_port() -> u16 {
    22
}
fn default_ssh_user() -> String {
    "root".to_string()
}
