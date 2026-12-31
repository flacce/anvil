use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserRole {
    Admin,
    User,
}

impl UserRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::User => "user",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("admin") {
            Self::Admin
        } else {
            Self::User
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    #[serde(default, skip_serializing)]
    pub password_hash: String,
    pub role: UserRole,
    /// Named RBAC role patterns matching Jenkins `RoleBasedAuthorizationStrategy` (e.g. `java`, `web`, `xlc`, `全部`).
    pub access_roles: Vec<String>,
    pub disabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Jenkins-style role-based job visibility rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RbacRole {
    pub name: String,
    /// Regex pattern matching job names (e.g. `^(backend|api|svc)-.*`, `.*web.*`).
    pub job_pattern: String,
    pub can_build: bool,
    pub can_edit: bool,
    pub can_cancel: bool,
}

impl RbacRole {
    pub fn matches_job(&self, job_name: &str) -> bool {
        if self.job_pattern == "*" || self.job_pattern == ".*" {
            return true;
        }
        Regex::new(&self.job_pattern)
            .map(|re| re.is_match(job_name))
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Maven,
    Frontend,
    Shell,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Maven => "maven",
            Self::Frontend => "frontend",
            Self::Shell => "shell",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "maven" => Self::Maven,
            "frontend" | "node" | "web" => Self::Frontend,
            _ => Self::Shell,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobParam {
    pub name: String,
    #[serde(default)]
    pub default_value: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: Uuid,
    pub name: String,
    pub view_name: String,
    pub description: String,
    pub kind: JobKind,
    pub enabled: bool,
    /// Git repository URL (optional for pure shell/ops jobs like `canal-reset-bin-log`).
    pub git_url: Option<String>,
    pub git_branch: String,
    /// Optional Maven goals/args (e.g. `clean package -DskipTests -pl module-api -am`).
    pub maven_args: Option<String>,
    /// Main shell commands executed after SCM checkout & optional Maven step.
    pub shell_script: String,
    /// Optional remote SSH publish target ID (replaces `publish-over-ssh`).
    pub ssh_target_id: Option<Uuid>,
    pub params: Vec<JobParam>,
    /// Retention policy (matching Jenkins `daysToKeep` / `numToKeep`).
    pub days_to_keep: i32,
    pub num_to_keep: i32,
    pub timeout_secs: u64,
    /// Whether to push build notifications to configured channels.
    pub wx_notify: bool,
    pub wx_webhook: Option<String>,
    /// Selected notification channel IDs. When empty and `wx_notify` is true, default enabled channels are used.
    #[serde(default)]
    pub notify_channel_ids: Vec<Uuid>,
    pub last_build_number: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildStatus {
    Queued,
    Running,
    Success,
    Failed,
    Aborted,
}

impl BuildStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Success => "success",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "success" => Self::Success,
            "aborted" => Self::Aborted,
            _ => Self::Failed,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Success | Self::Failed | Self::Aborted)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Build {
    pub id: Uuid,
    pub job_id: Uuid,
    pub job_name: String,
    pub build_number: i64,
    pub status: BuildStatus,
    pub triggered_by: String,
    pub trigger_source: String,
    pub git_branch: Option<String>,
    pub git_commit: Option<String>,
    pub git_message: Option<String>,
    pub params: BTreeMap<String, String>,
    pub exit_code: Option<i32>,
    pub log_path: String,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<i64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SshAuthType {
    #[default]
    Password,
    PrivateKey,
}

impl SshAuthType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::PrivateKey => "private_key",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "private_key" => Self::PrivateKey,
            _ => Self::Password,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SshTarget {
    pub id: Uuid,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub auth_type: SshAuthType,
    /// Whether an encrypted credential (password or private key) is stored.
    #[serde(default)]
    pub has_secret: bool,
    /// Non-sensitive display hint (never contains plaintext secrets).
    #[serde(default)]
    pub secret_hint: String,
    /// Legacy optional local private key path (retained only for old DB rows).
    #[serde(default)]
    pub key_path: Option<String>,
    pub remote_dir: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyChannelKind {
    Wechat,
    Webhook,
}

impl NotifyChannelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wechat => "wechat",
            Self::Webhook => "webhook",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("webhook") {
            Self::Webhook
        } else {
            Self::Wechat
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotifyChannel {
    pub id: Uuid,
    pub name: String,
    pub kind: NotifyChannelKind,
    pub webhook_url: String,
    pub enabled: bool,
    pub is_default: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GitAuthConfig {
    /// Optional hostname filter (e.g. `git.example.com`). Empty applies to all HTTPS repos.
    #[serde(default)]
    pub host: String,
    /// HTTPS Git username (e.g. `oauth2` for GitLab PAT or a regular username).
    #[serde(default)]
    pub username: String,
    /// Secret token or password (never returned in API GET responses).
    #[serde(default)]
    pub token: String,
}

/// Normalize a user-supplied Git host or URL into a lowercase host[:port] value.
pub fn normalize_git_host(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(rest) = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .or_else(|| s.strip_prefix("HTTPS://"))
        .or_else(|| s.strip_prefix("HTTP://"))
    {
        s = rest;
    }
    if let Some((host, _)) = s.split_once('/') {
        s = host;
    }
    if let Some((host, _)) = s.split_once('?') {
        s = host;
    }
    if let Some((host, _)) = s.split_once('#') {
        s = host;
    }
    if let Some((_, host)) = s.rsplit_once('@') {
        s = host;
    }
    s.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// Extract host[:port] from an HTTPS repository URL.
pub fn extract_git_https_host(repo_url: &str) -> Option<String> {
    let s = repo_url.trim();
    let lower = s.to_ascii_lowercase();
    if !lower.starts_with("https://") {
        return None;
    }
    let host = normalize_git_host(s);
    if host.is_empty() { None } else { Some(host) }
}

/// Return whether the configured Git credential matches the given repository URL.
pub fn git_auth_matches_host(auth_host: &str, has_token: bool, repo_url: &str) -> bool {
    if !has_token {
        return false;
    }
    let Some(repo_host) = extract_git_https_host(repo_url) else {
        return false;
    };
    let filter = normalize_git_host(auth_host);
    if filter.is_empty() {
        return true;
    }
    repo_host == filter || repo_host.starts_with(&format!("{filter}:"))
}

/// Split a job's `view_name` string into deduplicated view labels (supports multi-view membership).
pub fn parse_job_views(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split([',', '，', ';', '；', '、']) {
        let v = part.trim();
        if v.is_empty() || v.eq_ignore_ascii_case("all") {
            continue;
        }
        if !out.iter().any(|x: &String| x == v) {
            out.push(v.to_string());
        }
    }
    out
}

/// Join deduplicated view labels back into the persisted `view_name` column.
pub fn format_job_views(views: &[String]) -> String {
    let mut out = Vec::new();
    for v in views {
        let t = v.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("all") {
            continue;
        }
        if !out.iter().any(|x: &String| x == t) {
            out.push(t.to_string());
        }
    }
    out.join(", ")
}

/// Return whether a job belongs to the requested view (`"all"` matches every job).
pub fn job_in_view(raw: &str, view: &str) -> bool {
    let target = view.trim();
    if target.is_empty() || target.eq_ignore_ascii_case("all") {
        return true;
    }
    parse_job_views(raw).iter().any(|v| v == target)
}

/// Toggle a view label inside a comma-separated multi-view string.
pub fn toggle_job_view(raw: &str, target: &str) -> String {
    let t = target.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("all") {
        return format_job_views(&parse_job_views(raw));
    }
    let mut views = parse_job_views(raw);
    if let Some(pos) = views.iter().position(|v| v == t) {
        views.remove(pos);
    } else {
        views.push(t.to_string());
    }
    format_job_views(&views)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeChatConfig {
    pub enabled: bool,
    pub default_webhook: String,
    pub public_base_url: String,
}

impl Default for WeChatConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            default_webhook: String::new(),
            public_base_url: "http://127.0.0.1:8081".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSummary {
    pub job: Job,
    pub last_build: Option<Build>,
    pub active_build_id: Option<Uuid>,
}
