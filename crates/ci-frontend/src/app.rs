use std::collections::{BTreeMap, BTreeSet};

use ci_common::{
    AuthResponse, BatchViewRequest, Build, BuildStatus, ChangePasswordRequest, CreateUserRequest,
    GitAuthStatus, GitAuthVerifyRequest, GitAuthVerifyResponse, HealthResponse,
    ImportJenkinsRequest, ImportJenkinsResponse, Job, JobKind, JobParam, JobSummary, LogEvent,
    LoginRequest, NotifyChannel, NotifyChannelKind, RbacRole, RenameViewRequest, SshAuthType,
    SshTarget, TriggerBuildRequest, TriggerBuildResponse, UpdateGitAuthRequest, UpdateUserRequest,
    UpsertJobRequest, UpsertNotifyChannelRequest, UpsertSshTargetRequest, User, UserRole,
    VerifySshTargetResponse, WeChatConfig, extract_git_https_host, git_auth_matches_host,
    job_in_view, normalize_git_host,
    parse_job_views, toggle_job_view,
};
use leptos::prelude::*;
use leptos::task::spawn_local;
use uuid::Uuid;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{EventSource, HtmlElement, KeyboardEvent, MessageEvent};

use crate::ansi::{ansi_to_html, classify_line, strip_ansi};
use crate::api::{
    copy_to_clipboard, download_text_file, encode_uri_component, get_json, get_log_chunk,
    get_text, local_get, local_remove, local_set, origin, query_param, send_empty, send_json,
    send_json_detailed,
};
use crate::helpers::{
    LintLevel, SCRIPT_TEMPLATES, build_status_str, count_pattern_matches, diff_job_requests,
    fmt_duration, fmt_rel_time, fmt_uptime, job_effective_status, job_kind_str, lint_shell_script,
    short_repo_label, status_label, unique_views,
};
use crate::login_fx::{
    AuthState, CadenceMeter, FIELD_H, FIELD_W, cached_aurora_ribbon_path, cached_wave_path,
    grain_data_url, render_ambient_field,
};

#[derive(Clone)]
struct ToastItem {
    id: u64,
    msg: String,
    kind: &'static str,
}

#[derive(Clone)]
struct LogLine {
    n: usize,
    raw: String,
    plain: String,
    level: &'static str,
    html: String,
}

impl LogLine {
    fn from_raw(n: usize, raw: String) -> Self {
        let plain = strip_ansi(&raw);
        let level = classify_line(&plain);
        let html = ansi_to_html(&raw, "");
        Self {
            n,
            raw,
            plain,
            level,
            html,
        }
    }
}

/// Reusable zero-timer GPU-composited waveform backed by a cached Rust SVG path.
#[component]
fn SignalWave(
    #[prop(into)] class: Signal<String>,
) -> impl IntoView {
    view! {
        <svg class=move || class.get() viewBox="0 0 640 34" preserveAspectRatio="none">
            <path class="auth-wave-path" d=cached_wave_path()></path>
        </svg>
    }
}

/// Modern horizontal pipeline stage chain derived directly from job configuration.
#[component]
fn PipelineChain(job: Job, status: String) -> impl IntoView {
    let mut nodes: Vec<&'static str> = Vec::with_capacity(4);
    if job.git_url.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
        nodes.push("Git");
    }
    match job.kind {
        JobKind::Maven => nodes.push("Maven"),
        JobKind::Frontend => nodes.push("Build"),
        JobKind::Shell => {
            if nodes.is_empty() {
                nodes.push("Shell");
            }
        }
    }
    if job.ssh_target_id.is_some() {
        nodes.push("SSH");
    }
    if job.wx_notify || !job.notify_channel_ids.is_empty() {
        nodes.push("通知");
    }
    let len = nodes.len();
    let cls = format!("chain-bar {status}");
    view! {
        <div class=cls aria-label="构建链路">
            {nodes.into_iter().enumerate().map(|(idx, label)| {
                let is_last = idx + 1 == len;
                view! {
                    <span class="chain-node">
                        <span class="chain-dot"></span>
                        <span>{label}</span>
                    </span>
                    {(!is_last).then(|| view! { <span class="chain-link"></span> })}
                }
            }).collect_view()}
        </div>
    }
}

#[derive(Clone)]
struct JobDraft {
    id: Option<Uuid>,
    name: String,
    view_name: String,
    description: String,
    kind: JobKind,
    enabled: bool,
    git_url: String,
    git_branch: String,
    maven_args: String,
    shell_script: String,
    ssh_target_id: String,
    params: Vec<JobParam>,
    days_to_keep: i32,
    num_to_keep: i32,
    timeout_secs: u64,
    wx_notify: bool,
    wx_webhook: String,
    notify_channel_ids: BTreeSet<Uuid>,
}

impl JobDraft {
    fn new_default(view_name: String) -> Self {
        Self {
            id: None,
            name: String::new(),
            view_name,
            description: String::new(),
            kind: JobKind::Shell,
            enabled: true,
            git_url: String::new(),
            git_branch: "dev".to_string(),
            maven_args: String::new(),
            shell_script: String::new(),
            ssh_target_id: String::new(),
            params: Vec::new(),
            days_to_keep: 7,
            num_to_keep: 10,
            timeout_secs: 1800,
            wx_notify: true,
            wx_webhook: String::new(),
            notify_channel_ids: BTreeSet::new(),
        }
    }

    fn from_job(j: &Job) -> Self {
        Self {
            id: Some(j.id),
            name: j.name.clone(),
            view_name: j.view_name.clone(),
            description: j.description.clone(),
            kind: j.kind,
            enabled: j.enabled,
            git_url: j.git_url.clone().unwrap_or_default(),
            git_branch: j.git_branch.clone(),
            maven_args: j.maven_args.clone().unwrap_or_default(),
            shell_script: j.shell_script.clone(),
            ssh_target_id: j.ssh_target_id.map(|u| u.to_string()).unwrap_or_default(),
            params: j.params.clone(),
            days_to_keep: j.days_to_keep,
            num_to_keep: j.num_to_keep,
            timeout_secs: j.timeout_secs,
            wx_notify: j.wx_notify,
            wx_webhook: j.wx_webhook.clone().unwrap_or_default(),
            notify_channel_ids: j.notify_channel_ids.iter().copied().collect(),
        }
    }

    fn to_request(&self) -> UpsertJobRequest {
        UpsertJobRequest {
            name: self.name.trim().to_string(),
            view_name: if self.view_name.trim().is_empty() {
                "all".to_string()
            } else {
                self.view_name.trim().to_string()
            },
            description: self.description.trim().to_string(),
            kind: self.kind,
            enabled: self.enabled,
            git_url: Some(self.git_url.trim().to_string()).filter(|s| !s.is_empty()),
            git_branch: if self.git_branch.trim().is_empty() {
                "dev".to_string()
            } else {
                self.git_branch.trim().to_string()
            },
            maven_args: Some(self.maven_args.trim().to_string()).filter(|s| !s.is_empty()),
            shell_script: self.shell_script.clone(),
            ssh_target_id: Uuid::parse_str(self.ssh_target_id.trim()).ok(),
            params: self
                .params
                .iter()
                .filter(|p| !p.name.trim().is_empty())
                .cloned()
                .collect(),
            days_to_keep: self.days_to_keep,
            num_to_keep: self.num_to_keep,
            timeout_secs: self.timeout_secs,
            wx_notify: self.wx_notify,
            wx_webhook: Some(self.wx_webhook.trim().to_string()).filter(|s| !s.is_empty()),
            notify_channel_ids: self.notify_channel_ids.iter().copied().collect(),
        }
    }

    fn snapshot(&self) -> String {
        serde_json::to_string(&self.to_request()).unwrap_or_default()
    }
}

#[derive(Clone)]
struct ConfirmState {
    title: String,
    msg: String,
    confirm_label: String,
    danger: bool,
}

#[derive(Clone, Copy)]
struct AppCtx {
    token: RwSignal<String>,
    user: RwSignal<Option<AuthResponse>>,
    page: RwSignal<String>,
    view: RwSignal<String>,
    status_filter: RwSignal<String>,
    activity_filter: RwSignal<String>,
    layout: RwSignal<String>,
    theme: RwSignal<String>,
    search: RwSignal<String>,
    admin_nav_open: RwSignal<bool>,
    mobile_menu_open: RwSignal<bool>,

    health: RwSignal<Option<HealthResponse>>,
    jobs: RwSignal<Vec<JobSummary>>,
    builds: RwSignal<Vec<Build>>,
    ssh_targets: RwSignal<Vec<SshTarget>>,
    notify_channels: RwSignal<Vec<NotifyChannel>>,
    users: RwSignal<Vec<User>>,
    roles: RwSignal<Vec<RbacRole>>,
    wechat_cfg: RwSignal<WeChatConfig>,
    git_auth: RwSignal<GitAuthStatus>,
    git_auth_loaded: RwSignal<bool>,
    armed_build_job: RwSignal<Option<Uuid>>,

    // Job editor drawer
    job_drawer_open: RwSignal<bool>,
    job_draft: RwSignal<JobDraft>,
    job_snapshot: RwSignal<String>,

    // Views drawer
    views_drawer_open: RwSignal<bool>,
    batch_target_view: RwSignal<String>,
    batch_selected: RwSignal<BTreeSet<Uuid>>,

    // Build history drawer
    history_open: RwSignal<bool>,
    history_job: RwSignal<Option<Job>>,
    history_builds: RwSignal<Vec<Build>>,

    // Trigger build modal
    trigger_job: RwSignal<Option<Job>>,
    trigger_branch: RwSignal<String>,
    trigger_params: RwSignal<BTreeMap<String, String>>,

    // Log terminal modal
    log_open: RwSignal<bool>,
    log_fullscreen: RwSignal<bool>,
    log_build_id: RwSignal<Option<Uuid>>,
    log_job_id: RwSignal<Option<Uuid>>,
    log_job_name: RwSignal<String>,
    log_build_num: RwSignal<Option<i64>>,
    log_status: RwSignal<String>,
    log_meta: RwSignal<String>,
    log_lines: RwSignal<Vec<LogLine>>,
    log_loading: RwSignal<bool>,
    log_loading_more: RwSignal<bool>,
    log_has_more: RwSignal<bool>,
    log_total_lines: RwSignal<usize>,
    log_start_line: RwSignal<usize>,
    log_search: RwSignal<String>,
    log_only_errors: RwSignal<bool>,
    log_autoscroll: RwSignal<bool>,

    // Admin modals
    ssh_modal_open: RwSignal<bool>,
    user_modal_open: RwSignal<bool>,
    editing_user: RwSignal<Option<User>>,
    role_modal_open: RwSignal<bool>,
    editing_role: RwSignal<Option<RbacRole>>,
    notify_modal_open: RwSignal<bool>,
    editing_channel: RwSignal<Option<NotifyChannel>>,
    pw_modal_open: RwSignal<bool>,

    // Import feedback
    import_result: RwSignal<Option<String>>,

    // Confirm modal & toasts
    confirm_state: RwSignal<Option<ConfirmState>>,
    confirm_action: RwSignal<u64>,
    toasts: RwSignal<Vec<ToastItem>>,
    toast_seq: RwSignal<u64>,
}

// Global non-Send storage for browser-only handles (EventSource, confirm callback, login FX state)
thread_local! {
    static ACTIVE_ES: std::cell::RefCell<Option<EventSource>> = const { std::cell::RefCell::new(None) };
    static PENDING_CONFIRM: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    static LOGIN_CADENCE: std::cell::RefCell<CadenceMeter> = std::cell::RefCell::new(CadenceMeter::default());
    static LOGIN_RECT: std::cell::Cell<(f64, f64, f64, f64)> = const { std::cell::Cell::new((0.0, 0.0, 1.0, 1.0)) };
}

impl AppCtx {
    fn new() -> Self {
        let token = local_get("anvil_token")
            .or_else(|| local_get("vci_token"))
            .unwrap_or_default();
        let user = local_get("anvil_user")
            .or_else(|| local_get("vci_user"))
            .and_then(|s| serde_json::from_str::<AuthResponse>(&s).ok());
        let layout = local_get("anvil_layout").unwrap_or_else(|| "grid".to_string());
        let admin_nav_open = local_get("anvil_admin_nav_open").as_deref() == Some("1");

        let theme = local_get("anvil_theme")
            .filter(|t| t == "light" || t == "dark")
            .unwrap_or_else(|| "dark".to_string());
        Self {
            token: RwSignal::new(token),
            user: RwSignal::new(user),
            page: RwSignal::new("pipelines".to_string()),
            view: RwSignal::new("all".to_string()),
            status_filter: RwSignal::new("all".to_string()),
            activity_filter: RwSignal::new("all".to_string()),
            layout: RwSignal::new(layout),
            theme: RwSignal::new(theme),
            search: RwSignal::new(String::new()),
            admin_nav_open: RwSignal::new(admin_nav_open),
            mobile_menu_open: RwSignal::new(false),
            health: RwSignal::new(None),
            jobs: RwSignal::new(Vec::new()),
            builds: RwSignal::new(Vec::new()),
            ssh_targets: RwSignal::new(Vec::new()),
            notify_channels: RwSignal::new(Vec::new()),
            users: RwSignal::new(Vec::new()),
            roles: RwSignal::new(Vec::new()),
            wechat_cfg: RwSignal::new(WeChatConfig::default()),
            git_auth: RwSignal::new(GitAuthStatus {
                host: String::new(),
                username: String::new(),
                has_token: false,
                matched_jobs: 0,
            }),
            git_auth_loaded: RwSignal::new(false),
            armed_build_job: RwSignal::new(None),
            job_drawer_open: RwSignal::new(false),
            job_draft: RwSignal::new(JobDraft::new_default("ops".to_string())),
            job_snapshot: RwSignal::new(String::new()),
            views_drawer_open: RwSignal::new(false),
            batch_target_view: RwSignal::new(String::new()),
            batch_selected: RwSignal::new(BTreeSet::new()),
            history_open: RwSignal::new(false),
            history_job: RwSignal::new(None),
            history_builds: RwSignal::new(Vec::new()),
            trigger_job: RwSignal::new(None),
            trigger_branch: RwSignal::new(String::new()),
            trigger_params: RwSignal::new(BTreeMap::new()),
            log_open: RwSignal::new(false),
            log_fullscreen: RwSignal::new(false),
            log_build_id: RwSignal::new(None),
            log_job_id: RwSignal::new(None),
            log_job_name: RwSignal::new(String::new()),
            log_build_num: RwSignal::new(None),
            log_status: RwSignal::new(String::new()),
            log_meta: RwSignal::new(String::new()),
            log_lines: RwSignal::new(Vec::new()),
            log_loading: RwSignal::new(false),
            log_loading_more: RwSignal::new(false),
            log_has_more: RwSignal::new(false),
            log_total_lines: RwSignal::new(0),
            log_start_line: RwSignal::new(1),
            log_search: RwSignal::new(String::new()),
            log_only_errors: RwSignal::new(false),
            log_autoscroll: RwSignal::new(true),
            ssh_modal_open: RwSignal::new(false),
            user_modal_open: RwSignal::new(false),
            editing_user: RwSignal::new(None),
            role_modal_open: RwSignal::new(false),
            editing_role: RwSignal::new(None),
            notify_modal_open: RwSignal::new(false),
            editing_channel: RwSignal::new(None),
            pw_modal_open: RwSignal::new(false),
            import_result: RwSignal::new(None),
            confirm_state: RwSignal::new(None),
            confirm_action: RwSignal::new(0),
            toasts: RwSignal::new(Vec::new()),
            toast_seq: RwSignal::new(0),
        }
    }

    fn is_admin(self) -> bool {
        self.user
            .get_untracked()
            .map(|u| u.role == UserRole::Admin)
            .unwrap_or(false)
    }

    fn is_admin_reactive(self) -> bool {
        self.user
            .get()
            .map(|u| u.role == UserRole::Admin)
            .unwrap_or(false)
    }

    fn toast(self, msg: impl Into<String>, kind: &'static str) {
        let id = self.toast_seq.get_untracked() + 1;
        self.toast_seq.set(id);
        let msg = msg.into();
        self.toasts.update(|list| list.push(ToastItem { id, msg, kind }));
        let toasts = self.toasts;
        gloo_timeout(3200, move || {
            toasts.update(|list| list.retain(|t| t.id != id));
        });
    }

    fn confirm(
        self,
        title: impl Into<String>,
        msg: impl Into<String>,
        confirm_label: impl Into<String>,
        danger: bool,
        on_ok: impl FnOnce() + 'static,
    ) {
        PENDING_CONFIRM.with(|slot| *slot.borrow_mut() = Some(Box::new(on_ok)));
        self.confirm_state.set(Some(ConfirmState {
            title: title.into(),
            msg: msg.into(),
            confirm_label: confirm_label.into(),
            danger,
        }));
    }

    fn resolve_confirm(self, accepted: bool) {
        self.confirm_state.set(None);
        let cb = PENDING_CONFIRM.with(|slot| slot.borrow_mut().take());
        if accepted && let Some(f) = cb {
            f();
        }
        self.confirm_action.update(|n| *n += 1);
    }

    fn logout(self, silent: bool) {
        close_log_es();
        self.log_open.set(false);
        self.git_auth_loaded.set(false);
        self.token.set(String::new());
        self.user.set(None);
        local_remove("anvil_token");
        local_remove("anvil_user");
        local_remove("vci_token");
        local_remove("vci_user");
        if !silent {
            self.toast("已退出登录", "info");
        }
    }

    fn refresh_core(self) {
        let tok = self.token.get_untracked();
        if tok.is_empty() {
            return;
        }
        spawn_local(async move {
            match get_json::<HealthResponse>("/api/health", &tok).await {
                Ok(h) => self.health.set(Some(h)),
                Err(e) if e.contains("401") || e.contains("认证") => {
                    self.logout(true);
                    return;
                }
                Err(_) => {}
            }
            if let Ok(ga) = get_json::<GitAuthStatus>("/api/git-auth/summary", &tok).await {
                self.git_auth.set(ga);
                self.git_auth_loaded.set(true);
            }
            if let Ok(jobs) = get_json::<Vec<JobSummary>>("/api/jobs", &tok).await {
                self.jobs.set(jobs);
            }
        });
    }

    fn refresh_all(self) {
        self.refresh_core();
        if self.is_admin() {
            let tok = self.token.get_untracked();
            spawn_local(async move {
                if let Ok(list) = get_json::<Vec<SshTarget>>("/api/admin/ssh-targets", &tok).await {
                    self.ssh_targets.set(list);
                }
                if let Ok(list) =
                    get_json::<Vec<NotifyChannel>>("/api/admin/notify-channels", &tok).await
                {
                    self.notify_channels.set(list);
                }
            });
        }
        match self.page.get_untracked().as_str() {
            "activity" => self.load_activity(),
            "ssh" => self.load_ssh(),
            "users" => self.load_users_and_roles(),
            "settings" => self.load_settings(),
            _ => {}
        }
    }

    fn load_activity(self) {
        let tok = self.token.get_untracked();
        spawn_local(async move {
            match get_json::<Vec<Build>>("/api/builds?limit=60", &tok).await {
                Ok(list) => self.builds.set(list),
                Err(e) => self.toast(e, "err"),
            }
        });
    }

    fn load_ssh(self) {
        let tok = self.token.get_untracked();
        spawn_local(async move {
            match get_json::<Vec<SshTarget>>("/api/admin/ssh-targets", &tok).await {
                Ok(list) => self.ssh_targets.set(list),
                Err(e) => self.toast(e, "err"),
            }
        });
    }

    fn load_users_and_roles(self) {
        let tok = self.token.get_untracked();
        spawn_local(async move {
            match get_json::<Vec<User>>("/api/admin/users", &tok).await {
                Ok(list) => self.users.set(list),
                Err(e) => self.toast(format!("加载用户列表失败: {e}"), "err"),
            }
            match get_json::<Vec<RbacRole>>("/api/admin/roles", &tok).await {
                Ok(list) => self.roles.set(list),
                Err(e) => self.toast(format!("加载角色列表失败: {e}"), "err"),
            }
        });
    }

    fn load_settings(self) {
        let tok = self.token.get_untracked();
        spawn_local(async move {
            if let Ok(cfg) = get_json::<WeChatConfig>("/api/admin/wechat", &tok).await {
                self.wechat_cfg.set(cfg);
            }
            if let Ok(ga) = get_json::<GitAuthStatus>("/api/admin/git-auth", &tok).await {
                self.git_auth.set(ga);
                self.git_auth_loaded.set(true);
            }
            if let Ok(list) =
                get_json::<Vec<NotifyChannel>>("/api/admin/notify-channels", &tok).await
            {
                self.notify_channels.set(list);
            }
        });
    }

    fn arm_or_trigger_build(self, job: Job) {
        let jid = job.id;
        if self.armed_build_job.get_untracked() == Some(jid) {
            self.armed_build_job.set(None);
            self.trigger_direct(job);
        } else {
            self.armed_build_job.set(Some(jid));
            gloo_timeout(4000, move || {
                if self.armed_build_job.get_untracked() == Some(jid) {
                    self.armed_build_job.set(None);
                }
            });
        }
    }

    fn trigger_direct(self, job: Job) {
        let req = TriggerBuildRequest::default();
        let tok = self.token.get_untracked();
        spawn_local(async move {
            match send_json::<_, TriggerBuildResponse>(
                "POST",
                &format!("/api/jobs/{}/build", job.id),
                &tok,
                &req,
            )
            .await
            {
                Ok(resp) => {
                    self.toast(
                        format!("已触发 {} #{}", job.name, resp.build.build_number),
                        "ok",
                    );
                    self.open_log(
                        resp.build.id,
                        Some(job.id),
                        job.name,
                        Some(resp.build.build_number),
                        resp.build.status.as_str().to_string(),
                    );
                    self.refresh_core();
                }
                Err(e) => self.toast(e, "err"),
            }
        });
    }

    fn open_job_drawer(self, job: Option<Job>) {
        let cur_view = self.view.get_untracked();
        let draft = match job {
            Some(ref j) => JobDraft::from_job(j),
            None => JobDraft::new_default(if cur_view == "all" {
                "ops".to_string()
            } else {
                cur_view
            }),
        };
        let snap = draft.snapshot();
        self.job_draft.set(draft);
        self.job_snapshot.set(snap);
        self.job_drawer_open.set(true);
        if self.is_admin() {
            self.load_ssh();
            self.load_settings();
        }
    }

    fn request_close_job_drawer(self) {
        let cur = self.job_draft.get_untracked().snapshot();
        let orig = self.job_snapshot.get_untracked();
        if !orig.is_empty() && cur != orig {
            self.confirm(
                "放弃未保存修改",
                "当前任务有未保存的修改，确定放弃修改并关闭吗？",
                "放弃并关闭",
                true,
                move || {
                    self.job_snapshot.set(String::new());
                    self.job_drawer_open.set(false);
                },
            );
        } else {
            self.job_snapshot.set(String::new());
            self.job_drawer_open.set(false);
        }
    }

    fn open_views_drawer(self, preselect: Option<Uuid>, prefill: String) {
        let mut set = BTreeSet::new();
        if let Some(id) = preselect {
            set.insert(id);
        }
        self.batch_selected.set(set);
        let cur = self.view.get_untracked();
        self.batch_target_view.set(if !prefill.is_empty() {
            prefill
        } else if cur == "all" {
            String::new()
        } else {
            cur
        });
        self.views_drawer_open.set(true);
    }

    fn open_history(self, job: Job) {
        let tok = self.token.get_untracked();
        let jid = job.id;
        self.history_job.set(Some(job));
        self.history_builds.set(Vec::new());
        self.history_open.set(true);
        spawn_local(async move {
            match get_json::<Vec<Build>>(&format!("/api/jobs/{jid}/builds?limit=50"), &tok).await {
                Ok(list) => self.history_builds.set(list),
                Err(e) => self.toast(e, "err"),
            }
        });
    }

    fn open_trigger(self, job: Job) {
        let mut map = BTreeMap::new();
        for p in &job.params {
            map.insert(p.name.clone(), p.default_value.clone());
        }
        self.trigger_branch.set(job.git_branch.clone());
        self.trigger_params.set(map);
        self.trigger_job.set(Some(job));
    }

    fn load_log_tail(self, build_id: Uuid, tail: usize) {
        let tok = self.token.get_untracked();
        self.log_loading.set(true);
        spawn_local(async move {
            match get_log_chunk(&format!("/api/builds/{build_id}/log?tail={tail}"), &tok).await {
                Ok(chunk) => {
                    if self.log_build_id.get_untracked() != Some(build_id) {
                        return;
                    }
                    let start = chunk.start_line.max(1);
                    let lines: Vec<LogLine> = if chunk.text.is_empty() {
                        Vec::new()
                    } else {
                        chunk
                            .text
                            .lines()
                            .enumerate()
                            .map(|(i, l)| LogLine::from_raw(start + i, l.to_string()))
                            .collect()
                    };
                    self.log_total_lines.set(chunk.total_lines.max(lines.len()));
                    self.log_start_line.set(start);
                    self.log_has_more.set(chunk.has_more);
                    self.log_lines.set(lines);
                    if self.log_autoscroll.get_untracked() {
                        scroll_log_bottom();
                    }
                }
                Err(e) => self.toast(format!("加载日志失败: {e}"), "err"),
            }
            if self.log_build_id.get_untracked() == Some(build_id) {
                self.log_loading.set(false);
            }
        });
    }

    fn load_older_log(self, load_all: bool) {
        let Some(build_id) = self.log_build_id.get_untracked() else {
            return;
        };
        if self.log_loading_more.get_untracked() || !self.log_has_more.get_untracked() {
            return;
        }
        let before = self.log_start_line.get_untracked();
        if before <= 1 {
            self.log_has_more.set(false);
            return;
        }
        let limit = if load_all { 5000 } else { 500 };
        let tok = self.token.get_untracked();
        self.log_loading_more.set(true);
        spawn_local(async move {
            match get_log_chunk(
                &format!("/api/builds/{build_id}/log?before={before}&limit={limit}"),
                &tok,
            )
            .await
            {
                Ok(chunk) => {
                    if self.log_build_id.get_untracked() != Some(build_id) {
                        return;
                    }
                    let start = chunk.start_line.max(1);
                    let older: Vec<LogLine> = if chunk.text.is_empty() {
                        Vec::new()
                    } else {
                        chunk
                            .text
                            .lines()
                            .enumerate()
                            .map(|(i, l)| LogLine::from_raw(start + i, l.to_string()))
                            .collect()
                    };
                    self.log_total_lines.set(chunk.total_lines);
                    self.log_start_line.set(start);
                    self.log_has_more.set(chunk.has_more);
                    if !older.is_empty() {
                        self.log_lines.update(|cur| {
                            let mut merged = older;
                            merged.append(cur);
                            *cur = merged;
                        });
                    }
                }
                Err(e) => self.toast(format!("加载更早日志失败: {e}"), "err"),
            }
            if self.log_build_id.get_untracked() == Some(build_id) {
                self.log_loading_more.set(false);
            }
        });
    }

    fn open_log(
        self,
        build_id: Uuid,
        job_id: Option<Uuid>,
        job_name: String,
        build_num: Option<i64>,
        status: String,
    ) {
        close_log_es();
        let is_live = matches!(status.as_str(), "running" | "queued");
        self.log_build_id.set(Some(build_id));
        self.log_job_id.set(job_id);
        self.log_job_name.set(job_name);
        self.log_build_num.set(build_num);
        self.log_status.set(status);
        self.log_meta.set(String::new());
        self.log_lines.set(Vec::new());
        self.log_has_more.set(false);
        self.log_total_lines.set(0);
        self.log_start_line.set(1);
        self.log_loading.set(true);
        self.log_loading_more.set(false);
        self.log_open.set(true);

        let tok = self.token.get_untracked();
        spawn_local(async move {
            if let Ok(b) = get_json::<Build>(&format!("/api/builds/{build_id}"), &tok).await {
                if self.log_build_id.get_untracked() != Some(build_id) {
                    return;
                }
                self.log_job_id.set(Some(b.job_id));
                self.log_job_name.set(b.job_name);
                self.log_build_num.set(Some(b.build_number));
                self.log_status.set(b.status.as_str().to_string());
                let mut meta = Vec::new();
                if let Some(br) = b.git_branch {
                    meta.push(br);
                }
                if let Some(c) = b.git_commit {
                    meta.push(c.chars().take(7).collect());
                }
                meta.push(b.triggered_by);
                if let Some(d) = b.duration_ms {
                    meta.push(fmt_duration(Some(d)));
                }
                self.log_meta.set(meta.join(" · "));
            }
        });

        // Completed builds load only the tail chunk immediately (no unnecessary SSE stream).
        if !is_live {
            self.load_log_tail(build_id, 400);
            return;
        }

        let url = format!(
            "/api/builds/{build_id}/events?token={}",
            encode_uri_component(&self.token.get_untracked())
        );
        if let Ok(es) = EventSource::new(&url) {
            let on_msg = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
                if self.log_build_id.get_untracked() != Some(build_id) {
                    return;
                }
                let Some(raw_data) = ev.data().as_string() else {
                    return;
                };
                let Ok(parsed) = serde_json::from_str::<LogEvent>(&raw_data) else {
                    return;
                };
                self.log_loading.set(false);
                match parsed {
                    LogEvent::Line { seq, text } => {
                        let line = LogLine::from_raw(seq + 1, text);
                        self.log_lines.update(|lines| lines.push(line));
                        self.log_total_lines.update(|n| *n = (*n).max(seq + 1));
                        if self.log_autoscroll.get_untracked() {
                            scroll_log_bottom();
                        }
                    }
                    LogEvent::Done {
                        status,
                        duration_ms,
                        ..
                    } => {
                        self.log_status.set(build_status_str(status).to_string());
                        let cur_meta = self.log_meta.get_untracked();
                        if !cur_meta.contains('s') {
                            self.log_meta
                                .set(format!("{cur_meta} · {}", fmt_duration(Some(duration_ms))));
                        }
                        close_log_es();
                        self.refresh_core();
                    }
                }
            });
            es.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));
            on_msg.forget();

            let on_err = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                close_log_es();
                if self.log_lines.get_untracked().is_empty() {
                    self.load_log_tail(build_id, 400);
                } else {
                    self.log_loading.set(false);
                }
            });
            es.set_onerror(Some(on_err.as_ref().unchecked_ref()));
            on_err.forget();

            ACTIVE_ES.with(|slot| *slot.borrow_mut() = Some(es));
        } else {
            self.load_log_tail(build_id, 400);
        }
    }

    fn close_log(self) {
        close_log_es();
        self.log_open.set(false);
        self.log_fullscreen.set(false);
        self.log_build_id.set(None);
    }

    fn navigate(self, target: &str) {
        let next = if matches!(target, "ssh" | "users" | "settings") && !self.is_admin() {
            "pipelines"
        } else {
            target
        };
        self.page.set(next.to_string());
        self.mobile_menu_open.set(false);
        match next {
            "activity" => self.load_activity(),
            "ssh" => self.load_ssh(),
            "users" => self.load_users_and_roles(),
            "settings" => self.load_settings(),
            _ => {}
        }
    }
}

fn close_log_es() {
    ACTIVE_ES.with(|slot| {
        if let Some(es) = slot.borrow_mut().take() {
            es.close();
        }
    });
}

fn scroll_log_bottom() {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("log-output"))
    {
        el.set_scroll_top(el.scroll_height());
    }
}

fn gloo_timeout(ms: i32, f: impl FnOnce() + 'static) {
    if let Some(win) = web_sys::window() {
        let cb = Closure::once(f);
        let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            ms,
        );
        cb.forget();
    }
}

#[component]
pub fn App() -> impl IntoView {
    let ctx = AppCtx::new();

    // Global keyboard shortcuts (Ctrl+K search, Esc closes topmost layer with dirty guard)
    if let Some(win) = web_sys::window() {
        let cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            if (e.ctrl_key() || e.meta_key()) && e.key().eq_ignore_ascii_case("k") {
                e.prevent_default();
                if let Some(el) = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("global-search"))
                    && let Ok(html) = el.dyn_into::<HtmlElement>()
                {
                    let _ = html.focus();
                }
            } else if e.key() == "Escape" {
                if ctx.confirm_state.get_untracked().is_some() {
                    ctx.resolve_confirm(false);
                } else if ctx.log_open.get_untracked() {
                    ctx.close_log();
                } else if ctx.job_drawer_open.get_untracked() {
                    ctx.request_close_job_drawer();
                } else if ctx.history_open.get_untracked() {
                    ctx.history_open.set(false);
                } else if ctx.trigger_job.get_untracked().is_some() {
                    ctx.trigger_job.set(None);
                }
            }
        });
        let _ = win.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
        cb.forget();
    }

    // Periodic refresh every 8s when logged in
    if let Some(win) = web_sys::window() {
        let cb = Closure::<dyn FnMut()>::new(move || {
            if !ctx.token.get_untracked().is_empty() {
                ctx.refresh_core();
            }
        });
        let _ = win.set_interval_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            8000,
        );
        cb.forget();
    }

    // Persist and apply dark/light theme attribute on <html>
    Effect::new(move |_| {
        let t = ctx.theme.get();
        local_set("anvil_theme", &t);
        if let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.document_element())
        {
            let _ = el.set_attribute("data-theme", &t);
        }
    });

    // Initial load & ?build=<id> deep link
    Effect::new(move |_| {
        if !ctx.token.get().is_empty() {
            ctx.refresh_all();
            if let Some(bid) = query_param("build")
                && let Ok(id) = Uuid::parse_str(&bid)
                && ctx.log_build_id.get_untracked().is_none()
            {
                ctx.open_log(id, None, "构建日志".to_string(), None, "running".to_string());
            }
        }
    });

    view! {
        <Show
            when=move || !ctx.token.get().is_empty()
            fallback=move || view! { <LoginView ctx /> }
        >
            <CockpitShell ctx />
        </Show>
        <div class="toast-stack">
            {move || ctx.toasts.get().into_iter().map(|t| {
                let cls = format!("toast {}", t.kind);
                view! { <div class=cls>{t.msg}</div> }
            }).collect_view()}
        </div>
    }
}

#[component]
fn LoginView(ctx: AppCtx) -> impl IntoView {
    let username = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let err_msg = RwSignal::new(String::new());
    let auth_state = RwSignal::new(AuthState::Idle);

    let shell_ref = NodeRef::<leptos::html::Div>::new();
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let grain_style = format!("--grain-url: {};", grain_data_url());

    // Reset cadence meter on mount.
    LOGIN_CADENCE.with(|c| *c.borrow_mut() = CadenceMeter::default());
    LOGIN_RECT.with(|r| r.set((0.0, 0.0, 0.0, 0.0)));

    // Render the low-res deterministic field once on mount & whenever AuthState changes.
    // All continuous motion runs on the browser compositor via CSS keyframes.
    Effect::new(move |_| {
        let state = auth_state.get();
        let is_light = ctx.theme.get() == "light";
        if let Some(canvas) = canvas_ref.get() {
            render_ambient_field(&canvas, state, is_light);
        }
    });

    // Update cached rect on pointer enter to avoid layout thrashing on every pointermove.
    let on_pointer_enter = move |_| {
        if let Some(el) = shell_ref.get_untracked() {
            let rect = el.get_bounding_client_rect();
            LOGIN_RECT.with(|r| {
                r.set((
                    rect.left(),
                    rect.top(),
                    rect.width().max(1.0),
                    rect.height().max(1.0),
                ))
            });
            let _ = web_sys::HtmlElement::style(&el).set_property("--ptr-active", "1");
        }
    };

    // Pointer move updates CSS custom properties directly without VDOM re-renders.
    let on_pointer_move = move |ev: web_sys::PointerEvent| {
        let Some(el) = shell_ref.get_untracked() else {
            return;
        };
        let (mut left, mut top, mut w, mut h) = LOGIN_RECT.with(|r| r.get());
        if w <= 1.0 {
            let rect = el.get_bounding_client_rect();
            left = rect.left();
            top = rect.top();
            w = rect.width().max(1.0);
            h = rect.height().max(1.0);
            LOGIN_RECT.with(|r| r.set((left, top, w, h)));
        }
        let nx = (((ev.client_x() as f64 - left) / w) * 2.0 - 1.0).clamp(-1.0, 1.0);
        let ny = (((ev.client_y() as f64 - top) / h) * 2.0 - 1.0).clamp(-1.0, 1.0);
        let gx = ((nx + 1.0) * 50.0).clamp(0.0, 100.0);
        let gy = ((ny + 1.0) * 50.0).clamp(0.0, 100.0);
        let style = web_sys::HtmlElement::style(&el);
        let _ = style.set_property("--px", &format!("{nx:.3}"));
        let _ = style.set_property("--py", &format!("{ny:.3}"));
        let _ = style.set_property("--gx", &format!("{gx:.1}%"));
        let _ = style.set_property("--gy", &format!("{gy:.1}%"));
    };

    let on_pointer_leave = move |_| {
        if let Some(el) = shell_ref.get_untracked() {
            let style = web_sys::HtmlElement::style(&el);
            let _ = style.set_property("--ptr-active", "0");
            let _ = style.set_property("--px", "0");
            let _ = style.set_property("--py", "0");
            let _ = style.set_property("--gx", "50%");
            let _ = style.set_property("--gy", "35%");
        }
    };

    // Keystrokes only update CSS `--wave-amp`; the wave scroll itself runs at 60/120Hz in CSS.
    let on_pw_keydown = move |ev: KeyboardEvent| {
        if ev.key().len() == 1 || ev.key() == "Backspace" {
            let amp = LOGIN_CADENCE.with(|c| c.borrow_mut().record_keydown(js_sys::Date::now()));
            if let Some(el) = shell_ref.get_untracked() {
                let _ =
                    web_sys::HtmlElement::style(&el).set_property("--wave-amp", &format!("{amp:.2}"));
            }
        }
    };

    let on_field_focus = move |_| {
        if let Some(el) = shell_ref.get_untracked() {
            let _ = web_sys::HtmlElement::style(&el).set_property("--focus", "1");
        }
    };

    let on_field_blur = move |_| {
        if let Some(el) = shell_ref.get_untracked() {
            let _ = web_sys::HtmlElement::style(&el).set_property("--focus", "0");
        }
    };

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        err_msg.set(String::new());
        auth_state.set(AuthState::Verifying);

        let req = LoginRequest {
            username: username.get_untracked().trim().to_string(),
            password: password.get_untracked(),
        };

        spawn_local(async move {
            match send_json_detailed::<_, AuthResponse>("POST", "/api/auth/login", "", &req).await {
                Ok(data) => {
                    auth_state.set(AuthState::Ok);
                    local_set("anvil_token", &data.token);
                    if let Ok(raw) = serde_json::to_string(&data) {
                        local_set("anvil_user", &raw);
                    }
                    let token = data.token.clone();
                    ctx.user.set(Some(data));
                    if let Some(win) = web_sys::window() {
                        let cb = Closure::once_into_js(move || {
                            ctx.token.set(token);
                        });
                        let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                            cb.unchecked_ref(),
                            220,
                        );
                    } else {
                        ctx.token.set(token);
                    }
                }
                Err(e) => {
                    let next = AuthState::Rejected {
                        code: e.code_or_zero(),
                    };
                    auth_state.set(next);
                    let hint = next
                        .error_hint()
                        .map(|h| format!("{h} · "))
                        .unwrap_or_default();
                    err_msg.set(format!("{hint}{}", e.message));
                }
            }
        });
    };

    view! {
        <div
            class="auth-shell"
            node_ref=shell_ref
            style=grain_style
            on:pointerenter=on_pointer_enter
            on:pointermove=on_pointer_move
            on:pointerleave=on_pointer_leave
        >
            <div class=move || auth_state.get().field_class() aria-hidden="true">
                <canvas
                    class="auth-field-canvas"
                    node_ref=canvas_ref
                    width=FIELD_W
                    height=FIELD_H
                ></canvas>
            </div>
            <div class="auth-glow" aria-hidden="true"></div>
            <div class="auth-grain" aria-hidden="true"></div>
            <ThemeToggle ctx floating=true />
            <form
                class=move || auth_state.get().card_class()
                on:submit=on_submit
            >
                <div class="auth-card-sheen" aria-hidden="true"></div>
                <div class="brand-row">
                    <div class="logo-mark">
                        <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                            <path d="M4 17h16M6 17l1-5h10l1 5M5 8h14l-2 4H7L5 8zM9 4h6"/>
                        </svg>
                    </div>
                    <div>
                        <div class="brand-name">"Anvil "<span>"CI"</span></div>
                        <div class="brand-sub">"Pure-Rust Leptos WASM Console"</div>
                    </div>
                </div>
                <div class="field">
                    <label>"用户名"</label>
                    <input
                        type="text"
                        placeholder="admin"
                        autocomplete="username"
                        required
                        prop:value=move || username.get()
                        on:input=move |ev| username.set(event_target_value(&ev))
                        on:focus=on_field_focus
                        on:blur=on_field_blur
                    />
                </div>
                <div class="field">
                    <label>"密码"</label>
                    <input
                        type="password"
                        placeholder="输入密码"
                        autocomplete="current-password"
                        required
                        prop:value=move || password.get()
                        on:input=move |ev| password.set(event_target_value(&ev))
                        on:keydown=on_pw_keydown
                        on:focus=on_field_focus
                        on:blur=on_field_blur
                    />
                    <div class="auth-wave-wrap" aria-hidden="true">
                        <div class="auth-wave-baseline-line"></div>
                        <div class="auth-wave-scale">
                            <SignalWave class=Signal::derive(move || auth_state.get().wave_class().to_string()) />
                        </div>
                    </div>
                </div>
                <button
                    type="submit"
                    class="btn primary lg full-w auth-submit"
                    disabled=move || auth_state.get().is_busy()
                >
                    {move || auth_state.get().button_label()}
                </button>
                <p class="form-err">{move || err_msg.get()}</p>
            </form>
        </div>
    }
}

/// Compact dark/light theme switcher button backed by `ctx.theme`.
#[component]
fn ThemeToggle(ctx: AppCtx, #[prop(optional)] floating: bool) -> impl IntoView {
    let cls = if floating { "icon-btn theme-float" } else { "icon-btn theme-btn" };
    view! {
        <button
            type="button"
            class=cls
            title=move || if ctx.theme.get() == "light" { "切换深色背景" } else { "切换浅色背景" }
            aria-label="切换深浅主题"
            on:click=move |_| ctx.theme.update(|t| *t = if t == "light" { "dark".to_string() } else { "light".to_string() })
        >
            {move || if ctx.theme.get() == "light" {
                view! {
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M21 12.8A9 9 0 1111.2 3 7 7 0 0021 12.8z"/>
                    </svg>
                }.into_any()
            } else {
                view! {
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                        <circle cx="12" cy="12" r="4"/>
                        <path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"/>
                    </svg>
                }.into_any()
            }}
        </button>
    }
}

#[component]
fn CockpitShell(ctx: AppCtx) -> impl IntoView {
    let ambient_ref = NodeRef::<leptos::html::Canvas>::new();
    let grain_style = format!("--grain-url: {};", grain_data_url());

    // Reuse the login ambient FBM canvas in the build console (renders only on mount / active state change).
    Effect::new(move |_| {
        let active = ctx
            .health
            .get()
            .map(|h| h.active_builds + h.queued_builds > 0)
            .unwrap_or(false);
        let state = if active {
            AuthState::Verifying
        } else {
            AuthState::Idle
        };
        let is_light = ctx.theme.get() == "light";
        if let Some(canvas) = ambient_ref.get() {
            render_ambient_field(&canvas, state, is_light);
        }
    });

    view! {
        <div class="app-shell" style=grain_style>
            <div class="console-ambient" aria-hidden="true">
                <div class=move || {
                    let active = ctx.health.get().map(|h| h.active_builds + h.queued_builds > 0).unwrap_or(false);
                    if active { "auth-field-layer is-verifying console-field-layer" } else { "auth-field-layer console-field-layer" }
                }>
                    <canvas
                        class="auth-field-canvas console-field-canvas"
                        node_ref=ambient_ref
                        width=FIELD_W
                        height=FIELD_H
                    ></canvas>
                </div>
                <div class="console-glow"></div>
                <div class="auth-grain console-grain"></div>
            </div>
            <aside class=move || if ctx.mobile_menu_open.get() { "sidebar open" } else { "sidebar" }>
                <div class="side-brand">
                    <div class="logo-mark sm">
                        <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                            <path d="M4 17h16M6 17l1-5h10l1 5M5 8h14l-2 4H7L5 8zM9 4h6"/>
                        </svg>
                    </div>
                    <div class="side-brand-text">
                        <span class="brand-name sm">"Anvil "<span>"CI"</span></span>
                        <span class="mono muted xs">
                            {move || ctx.health.get().map(|h| format!("v{}", h.version)).unwrap_or_else(|| "v0.1.0".to_string())}
                        </span>
                    </div>
                </div>

                <nav class="side-nav">
                    <div class="nav-group-label">"工作台"</div>
                    <button
                        class=move || if ctx.page.get() == "pipelines" { "nav-item active" } else { "nav-item" }
                        on:click=move |_| ctx.navigate("pipelines")
                    >
                        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8">
                            <rect x="3" y="4" width="7" height="7" rx="1.5"/>
                            <rect x="14" y="4" width="7" height="7" rx="1.5"/>
                            <rect x="3" y="13" width="7" height="7" rx="1.5"/>
                            <path d="M14 16.5h7M17.5 13v7"/>
                        </svg>
                        <span>"流水线任务"</span>
                        <span class="nav-badge">{move || ctx.health.get().map(|h| h.job_count).unwrap_or_else(|| ctx.jobs.get().len())}</span>
                    </button>
                    <button
                        class=move || if ctx.page.get() == "activity" { "nav-item active" } else { "nav-item" }
                        on:click=move |_| ctx.navigate("activity")
                    >
                        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8">
                            <path d="M3 12h4l3-8 4 16 3-8h4"/>
                        </svg>
                        <span>"构建活动"</span>
                        <Show when=move || ctx.health.get().map(|h| h.active_builds + h.queued_builds > 0).unwrap_or(false)>
                            <span class="pulse-dot"></span>
                        </Show>
                    </button>
                </nav>

                <div class="side-footer">
                    <div class="exec-meter">
                        <div class="exec-meter-head">
                            <span>"执行器负载"</span>
                            <span class="mono">
                                {move || {
                                    ctx.health.get()
                                        .map(|h| format!("{}/{}", h.active_builds, h.max_executors))
                                        .unwrap_or_else(|| "0/4".to_string())
                                }}
                            </span>
                        </div>
                        <div class="progress-track">
                            <div
                                class="progress-fill"
                                style=move || {
                                    let pct = ctx.health.get()
                                        .map(|h| if h.max_executors == 0 { 0 } else { (h.active_builds * 100 / h.max_executors).min(100) })
                                        .unwrap_or(0);
                                    format!("width:{pct}%")
                                }
                            ></div>
                        </div>
                        <div class="muted xs">
                            {move || {
                                ctx.health.get()
                                    .map(|h| format!("队列 {} · 运行中 {}", h.queued_builds, h.active_builds))
                                    .unwrap_or_else(|| "队列 0 · 运行中 0".to_string())
                            }}
                        </div>
                        <Show when=move || ctx.health.get().map(|h| h.active_builds > 0).unwrap_or(false)>
                            <div class="fx-wave-mini" aria-hidden="true">
                                <SignalWave class=Signal::derive(|| "auth-wave verifying".to_string()) />
                            </div>
                        </Show>
                    </div>

                    <Show when=move || ctx.is_admin_reactive()>
                        <div class="admin-collapse">
                            <button
                                type="button"
                                class="collapse-head"
                                aria-expanded=move || if ctx.admin_nav_open.get() { "true" } else { "false" }
                                on:click=move |_| {
                                    let next = !ctx.admin_nav_open.get_untracked();
                                    ctx.admin_nav_open.set(next);
                                    local_set("anvil_admin_nav_open", if next { "1" } else { "0" });
                                }
                            >
                                <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8">
                                    <path d="M12 2l7 4v6c0 5-3.5 8.5-7 10-3.5-1.5-7-5-7-10V6l7-4z"/>
                                </svg>
                                <span>"系统管理"</span>
                                <svg class="chev" viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2">
                                    <path d="M6 9l6 6 6-6"/>
                                </svg>
                            </button>
                            <Show when=move || ctx.admin_nav_open.get()>
                                <div class="collapse-body">
                                    <button
                                        class=move || if ctx.page.get() == "ssh" { "nav-item sm active" } else { "nav-item sm" }
                                        on:click=move |_| ctx.navigate("ssh")
                                    >
                                        <span>"SSH 目标"</span>
                                    </button>
                                    <button
                                        class=move || if ctx.page.get() == "users" { "nav-item sm active" } else { "nav-item sm" }
                                        on:click=move |_| ctx.navigate("users")
                                    >
                                        <span>"用户与角色"</span>
                                    </button>
                                    <button
                                        class=move || if ctx.page.get() == "settings" { "nav-item sm active" } else { "nav-item sm" }
                                        on:click=move |_| ctx.navigate("settings")
                                    >
                                        <span>"通知与导入"</span>
                                    </button>
                                </div>
                            </Show>
                        </div>
                    </Show>

                    <div class="user-card">
                        <div class="avatar">
                            {move || ctx.user.get().map(|u| u.username.chars().next().unwrap_or('A').to_ascii_uppercase().to_string()).unwrap_or_else(|| "A".to_string())}
                        </div>
                        <div class="user-info">
                            <div class="user-name">{move || ctx.user.get().map(|u| u.username).unwrap_or_default()}</div>
                            <div class="muted xs">{move || if ctx.is_admin_reactive() { "管理员" } else { "普通用户" }}</div>
                        </div>
                        <button class="icon-btn" title="修改密码" on:click=move |_| ctx.pw_modal_open.set(true)>
                            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8">
                                <rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 018 0v4"/>
                            </svg>
                        </button>
                        <button class="icon-btn" title="退出登录" on:click=move |_| ctx.logout(false)>
                            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8">
                                <path d="M9 21H5a2 2 0 01-2-2V5a2 2 0 012-2h4M16 17l5-5-5-5M21 12H9"/>
                            </svg>
                        </button>
                    </div>
                </div>
            </aside>

            <div class="main-col">
                <header class="topbar">
                    <button class="icon-btn mobile-only" title="菜单" on:click=move |_| ctx.mobile_menu_open.update(|v| *v = !*v)>
                        <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2">
                            <path d="M4 6h16M4 12h16M4 18h16"/>
                        </svg>
                    </button>
                    <button
                        type="button"
                        class=move || {
                            let active = ctx.health.get().map(|h| h.active_builds + h.queued_builds > 0).unwrap_or(false);
                            if active { "topbar-aurora is-active" } else { "topbar-aurora" }
                        }
                        title="Anvil Aurora Telemetry — 点击返回流水线总览"
                        on:click=move |_| ctx.page.set("pipelines".to_string())
                    >
                        <span class="aurora-orb" aria-hidden="true">
                            <span class="aurora-orb-ring"></span>
                            <span class="aurora-orb-core"></span>
                        </span>
                        <span class="aurora-wave-wrap" aria-hidden="true">
                            <svg class="aurora-wave-svg primary" viewBox="0 0 640 34" preserveAspectRatio="none">
                                <defs>
                                    <linearGradient id="anvilAuroraGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                                        <stop offset="0%" style="stop-color:var(--accent)"/>
                                        <stop offset="50%" style="stop-color:var(--accent-3)"/>
                                        <stop offset="100%" style="stop-color:var(--accent-2)"/>
                                    </linearGradient>
                                </defs>
                                <path d=cached_wave_path() stroke="url(#anvilAuroraGrad)" stroke-width="1.9" fill="none" stroke-linecap="round"/>
                            </svg>
                            <svg class="aurora-wave-svg secondary" viewBox="0 0 640 34" preserveAspectRatio="none">
                                <path d=cached_aurora_ribbon_path() stroke="url(#anvilAuroraGrad)" stroke-width="1.3" fill="none" stroke-linecap="round"/>
                            </svg>
                        </span>
                        <span class="aurora-telemetry">
                            <span class="aurora-code mono">
                                {move || {
                                    let h = ctx.health.get();
                                    let active = h.as_ref().map(|x| x.active_builds + x.queued_builds).unwrap_or(0);
                                    let max_e = h.as_ref().map(|x| x.max_executors).unwrap_or(4);
                                    let jobs = ctx.jobs.get();
                                    let failed = jobs.iter().filter(|j| j.last_build.as_ref().map(|b| b.status == BuildStatus::Failed).unwrap_or(false)).count();
                                    if active > 0 {
                                        format!("FLOW {active}/{max_e}")
                                    } else if failed > 0 {
                                        format!("WARN {failed}")
                                    } else {
                                        format!("AURORA · {}", jobs.len())
                                    }
                                }}
                            </span>
                            <span class="aurora-spec" aria-hidden="true">
                                {move || {
                                    let jobs = ctx.jobs.get();
                                    let total = jobs.len().max(1) as f64;
                                    let mut ok = 0usize;
                                    let mut run = 0usize;
                                    let mut err = 0usize;
                                    for j in &jobs {
                                        match j.last_build.as_ref().map(|b| &b.status) {
                                            Some(BuildStatus::Success) => ok += 1,
                                            Some(BuildStatus::Running) | Some(BuildStatus::Queued) => run += 1,
                                            Some(BuildStatus::Failed) => err += 1,
                                            _ => {}
                                        }
                                    }
                                    let idle = jobs.len().saturating_sub(ok + run + err);
                                    let ok_w = format!("width:{:.1}%", ok as f64 * 100.0 / total);
                                    let run_w = format!("width:{:.1}%", run as f64 * 100.0 / total);
                                    let err_w = format!("width:{:.1}%", err as f64 * 100.0 / total);
                                    let idle_w = format!("width:{:.1}%", idle as f64 * 100.0 / total);
                                    view! {
                                        <span class="aurora-spec-seg ok" style=ok_w></span>
                                        <span class="aurora-spec-seg run" style=run_w></span>
                                        <span class="aurora-spec-seg err" style=err_w></span>
                                        <span class="aurora-spec-seg idle" style=idle_w></span>
                                    }
                                }}
                            </span>
                        </span>
                    </button>
                    <div class="spacer"></div>
                    <span class="live-chip">
                        <span class="dot ok"></span>
                        <span>{move || ctx.health.get().map(|h| format!("运行 {}", fmt_uptime(h.uptime_secs))).unwrap_or_else(|| "在线".to_string())}</span>
                    </span>
                    <ThemeToggle ctx />
                    <button class="btn ghost sm" on:click=move |_| { ctx.refresh_all(); ctx.toast("已刷新", "info"); }>"刷新"</button>
                    <Show when=move || ctx.is_admin_reactive()>
                        <button class="btn primary sm" on:click=move |_| ctx.open_job_drawer(None)>"+ 新建任务"</button>
                    </Show>
                </header>

                <main class="content">
                    {move || match ctx.page.get().as_str() {
                        "activity" => view! { <ActivityPage ctx /> }.into_any(),
                        "ssh" => view! { <SshPage ctx /> }.into_any(),
                        "users" => view! { <UsersPage ctx /> }.into_any(),
                        "settings" => view! { <SettingsPage ctx /> }.into_any(),
                        _ => view! { <PipelinesPage ctx /> }.into_any(),
                    }}
                </main>
            </div>
        </div>

        <JobDrawer ctx />
        <ViewsDrawer ctx />
        <HistoryDrawer ctx />
        <TriggerModal ctx />
        <LogModal ctx />
        <SshModal ctx />
        <UserModal ctx />
        <RoleModal ctx />
        <NotifyModal ctx />
        <PasswordModal ctx />
        <ConfirmModal ctx />
    }
}

#[component]
fn PipelinesPage(ctx: AppCtx) -> impl IntoView {
    let filtered = move || {
        let q = ctx.search.get().trim().to_ascii_lowercase();
        let v = ctx.view.get();
        let sf = ctx.status_filter.get();
        ctx.jobs
            .get()
            .into_iter()
            .filter(|item| {
                if !job_in_view(&item.job.view_name, &v) {
                    return false;
                }
                if sf != "all" && job_effective_status(item) != sf {
                    return false;
                }
                if !q.is_empty() {
                    let hay = format!(
                        "{} {} {} {} {}",
                        item.job.name,
                        item.job.view_name,
                        item.job.git_branch,
                        item.job.description,
                        job_kind_str(item.job.kind)
                    )
                    .to_ascii_lowercase();
                    if !hay.contains(&q) {
                        return false;
                    }
                }
                true
            })
            .collect::<Vec<_>>()
    };

    view! {
        <section class="page">
            <div class="kpi-strip">
                <div class="kpi-card">
                    <div class="kpi-label">"总任务数"</div>
                    <div class="kpi-value">{move || ctx.jobs.get().len()}</div>
                    <div class="kpi-sub">
                        {move || {
                            let list = ctx.jobs.get();
                            let en = list.iter().filter(|x| x.job.enabled).count();
                            format!("已启用 {en} · 禁用 {}", list.len() - en)
                        }}
                    </div>
                </div>
                <div class="kpi-card accent">
                    <div class="kpi-label">"正在运行 / 队列"</div>
                    <div class="kpi-value">{move || ctx.health.get().map(|h| h.active_builds).unwrap_or(0)}</div>
                    <div class="kpi-sub">{move || format!("队列等待 {}", ctx.health.get().map(|h| h.queued_builds).unwrap_or(0))}</div>
                </div>
                <div class="kpi-card ok">
                    <div class="kpi-label">"最近成功率"</div>
                    <div class="kpi-value">
                        {move || {
                            let list = ctx.jobs.get();
                            let wb: Vec<_> = list.iter().filter_map(|x| x.last_build.as_ref()).collect();
                            if wb.is_empty() { "—".to_string() } else {
                                let succ = wb.iter().filter(|b| b.status == BuildStatus::Success).count();
                                format!("{}%", (succ * 100) / wb.len())
                            }
                        }}
                    </div>
                    <div class="kpi-sub">"基于最近构建状态"</div>
                </div>
                <div class="kpi-card err">
                    <div class="kpi-label">"失败任务"</div>
                    <div class="kpi-value">
                        {move || ctx.jobs.get().iter().filter(|x| x.last_build.as_ref().map(|b| b.status == BuildStatus::Failed).unwrap_or(false)).count()}
                    </div>
                    <div class="kpi-sub">"待排查"</div>
                </div>
            </div>

            <div class="toolbar">
                <div class="pill-tabs">
                    {move || {
                        let jobs = ctx.jobs.get();
                        let mut views = vec!["all".to_string()];
                        views.extend(unique_views(&jobs));
                        let cur = ctx.view.get();
                        views.into_iter().map(|v| {
                            let count = if v == "all" { jobs.len() } else { jobs.iter().filter(|x| job_in_view(&x.job.view_name, &v)).count() };
                            let active = cur == v;
                            let v_click = v.clone();
                            view! {
                                <button
                                    class=if active { "pill-tab active" } else { "pill-tab" }
                                    on:click=move |_| ctx.view.set(v_click.clone())
                                >
                                    <span>{v}</span>
                                    <span class="mono muted">{count}</span>
                                </button>
                            }
                        }).collect_view()
                    }}
                </div>
                <Show when=move || ctx.is_admin_reactive()>
                    <button class="btn ghost sm" on:click=move |_| ctx.open_views_drawer(None, String::new())>"管理视图"</button>
                </Show>
                <div class="search-box toolbar-search">
                    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2">
                        <circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/>
                    </svg>
                    <input
                        id="global-search"
                        type="text"
                        placeholder="搜索任务名、分支、描述..."
                        prop:value=move || ctx.search.get()
                        on:input=move |ev| ctx.search.set(event_target_value(&ev))
                    />
                    <kbd>"Ctrl+K"</kbd>
                </div>
                <select
                    class="select-sm"
                    prop:value=move || ctx.status_filter.get()
                    on:change=move |ev| ctx.status_filter.set(event_target_value(&ev))
                >
                    <option value="all">"全部状态"</option>
                    <option value="running">"构建中"</option>
                    <option value="success">"成功"</option>
                    <option value="failed">"失败"</option>
                    <option value="aborted">"已取消"</option>
                    <option value="idle">"未构建"</option>
                    <option value="disabled">"已禁用"</option>
                </select>
                <div class="seg-group">
                    <button
                        class=move || if ctx.layout.get() == "grid" { "seg-btn active" } else { "seg-btn" }
                        title="卡片视图"
                        on:click=move |_| { ctx.layout.set("grid".to_string()); local_set("anvil_layout", "grid"); }
                    >
                        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2">
                            <rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/>
                            <rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/>
                        </svg>
                    </button>
                    <button
                        class=move || if ctx.layout.get() == "table" { "seg-btn active" } else { "seg-btn" }
                        title="列表视图"
                        on:click=move |_| { ctx.layout.set("table".to_string()); local_set("anvil_layout", "table"); }
                    >
                        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2">
                            <path d="M4 6h16M4 12h16M4 18h16"/>
                        </svg>
                    </button>
                </div>
            </div>

            {move || {
                let list = filtered();
                if list.is_empty() {
                    return view! { <div class="job-grid"><div class="empty-state">"没有匹配的任务"</div></div> }.into_any();
                }
                let admin = ctx.is_admin_reactive();
                if ctx.layout.get() == "table" {
                    view! {
                        <div class="panel">
                            <div class="table-wrap">
                                <table class="data-table jobs-table">
                                    <thead>
                                        <tr>
                                            <th class="col-status">"状态"</th>
                                            <th class="col-name">"任务名称"</th>
                                            <th class="col-view">"视图"</th>
                                            <th class="col-kind">"类型"</th>
                                            <th class="col-branch">"分支"</th>
                                            <th class="col-last">"最近构建"</th>
                                            <th class="col-dur num">"耗时"</th>
                                            <th class="col-ops right">"操作"</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {list.into_iter().map(|item| {
                                            let st = job_effective_status(&item);
                                            let build_num = if item.active_build_id.is_some() {
                                                None
                                            } else {
                                                item.last_build.as_ref().map(|b| b.build_number)
                                            };
                                            let status_txt = if item.active_build_id.is_some() {
                                                "构建中".to_string()
                                            } else if let Some(ref b) = item.last_build {
                                                status_label(b.status.as_str()).to_string()
                                            } else {
                                                status_label(st).to_string()
                                            };
                                            let kind_s = job_kind_str(item.job.kind);
                                            let j1 = item.job.clone();
                                            let j2 = item.job.clone();
                                            let j3 = item.job.clone();
                                            let j4 = item.job.clone();
                                            let log_target = item.active_build_id.or_else(|| item.last_build.as_ref().map(|b| b.id));
                                            let log_num = if item.active_build_id.is_some() { None } else { item.last_build.as_ref().map(|b| b.build_number) };
                                            let log_name = item.job.name.clone();
                                            let log_st = st.to_string();
                                            let desc = item.job.description.trim_start_matches('#').trim().to_string();
                                            let vname = item.job.view_name.clone();
                                            let last_time = item.last_build.as_ref().map(|b| fmt_rel_time(&b.created_at.to_rfc3339()));
                                            let last_by = item.last_build.as_ref().map(|b| b.triggered_by.clone());
                                            let last_dur = item.last_build.as_ref().map(|b| fmt_duration(b.duration_ms));
                                            let row_cls = if item.job.enabled { "" } else { "is-disabled" };
                                            let has_git = item.job.git_url.is_some();
                                            let branch_name = item.job.git_branch.clone();
                                            let https_repo = item.job.git_url.as_deref().and_then(|u| extract_git_https_host(u).map(|h| (u.to_string(), h)));
                                            view! {
                                                <tr class=row_cls>
                                                    <td class="col-status">
                                                        <span class=format!("status-pill {st}")>
                                                            {build_num.map(|n| view! { <span class="st-num">{format!("#{n}")}</span> })}
                                                            <span>{status_txt}</span>
                                                        </span>
                                                    </td>
                                                    <td class="col-name">
                                                        <div class="job-name-cell">
                                                            <span class=format!("kind-dot {kind_s}") aria-hidden="true"></span>
                                                            <div class="job-name-stack">
                                                                <div class="job-name-title" title=item.job.name.clone()>{item.job.name.clone()}</div>
                                                                {(!desc.is_empty()).then(|| view! { <div class="muted xs table-desc" title=desc.clone()>{desc.clone()}</div> })}
                                                            </div>
                                                        </div>
                                                    </td>
                                                    <td class="col-view">
                                                        <div class="view-chips-cell">
                                                            {parse_job_views(&vname).into_iter().map(|single_v| {
                                                                let j_click = j4.clone();
                                                                let v_arg = single_v.clone();
                                                                view! {
                                                                    <span
                                                                        class=if admin { "meta-chip view-chip editable" } else { "meta-chip view-chip" }
                                                                        on:click=move |_| if admin { ctx.open_views_drawer(Some(j_click.id), v_arg.clone()); }
                                                                    >
                                                                        <span class="view-hash" aria-hidden="true">"#"</span>
                                                                        <span>{single_v}</span>
                                                                    </span>
                                                                }
                                                            }).collect_view()}
                                                        </div>
                                                    </td>
                                                    <td class="col-kind"><span class=format!("meta-chip kind-{kind_s}")>{kind_s}</span></td>
                                                    <td class="col-branch">
                                                        {if has_git {
                                                            view! {
                                                                <div class="branch-cell">
                                                                    <span class="branch-pill" title=branch_name.clone()>
                                                                        <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                                                                            <circle cx="4" cy="3.5" r="1.5"/>
                                                                            <circle cx="4" cy="12.5" r="1.5"/>
                                                                            <circle cx="12" cy="5.5" r="1.5"/>
                                                                            <path d="M4 5v6M12 7c0 2.5-2 3.5-8 3.5"/>
                                                                        </svg>
                                                                        <span class="mono">{branch_name.clone()}</span>
                                                                    </span>
                                                                    {https_repo.map(|(url, host)| view! {
                                                                        {move || {
                                                                            if !ctx.git_auth_loaded.get() {
                                                                                return ().into_any();
                                                                            }
                                                                            let ga = ctx.git_auth.get();
                                                                            if git_auth_matches_host(&ga.host, ga.has_token, &url) {
                                                                                ().into_any()
                                                                            } else {
                                                                                let tip = format!("该 HTTPS 仓库 ({host}) 尚未匹配到 Git 凭据");
                                                                                view! { <span class="meta-chip cred-warn" title=tip>"缺凭据"</span> }.into_any()
                                                                            }
                                                                        }}
                                                                    })}
                                                                </div>
                                                            }.into_any()
                                                        } else {
                                                            view! { <span class="muted xs">"—"</span> }.into_any()
                                                        }}
                                                    </td>
                                                    <td class="col-last">
                                                        {match (last_time, last_by) {
                                                            (Some(t), Some(by)) => {
                                                                let initial = by.chars().next().map(|c| c.to_ascii_uppercase().to_string()).unwrap_or_else(|| "?".to_string());
                                                                view! {
                                                                    <div class="last-build-cell">
                                                                        <span class="last-build-time">
                                                                            <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round">
                                                                                <circle cx="8" cy="8" r="6"/>
                                                                                <path d="M8 4.8V8l2.2 1.4"/>
                                                                            </svg>
                                                                            <span>{t}</span>
                                                                        </span>
                                                                        <span class="last-build-by">
                                                                            <span class="mini-avatar" aria-hidden="true">{initial}</span>
                                                                            <span>{by}</span>
                                                                        </span>
                                                                    </div>
                                                                }.into_any()
                                                            }
                                                            _ => view! { <span class="muted xs">"—"</span> }.into_any(),
                                                        }}
                                                    </td>
                                                    <td class="col-dur num">
                                                        {match last_dur {
                                                            Some(d) => view! { <span class="dur-pill">{d}</span> }.into_any(),
                                                            None => view! { <span class="muted xs">"—"</span> }.into_any(),
                                                        }}
                                                    </td>
                                                    <td class="col-ops right">
                                                        <div class="row-actions">
                                                            {let j1_id = item.job.id; view! {
                                                            <button
                                                                class=move || if ctx.armed_build_job.get() == Some(j1_id) { "btn warn xs" } else { "btn primary xs" }
                                                                disabled=!item.job.enabled
                                                                on:click=move |_| ctx.arm_or_trigger_build(j1.clone())
                                                            >{move || if ctx.armed_build_job.get() == Some(j1_id) { "确认构建?" } else { "构建" }}</button>
                                                            }}
                                                            <div class="op-group">
                                                                {let j_log_id = item.job.id; log_target.map(|bid| view! {
                                                                    <button class="op-btn" on:click=move |_| ctx.open_log(bid, Some(j_log_id), log_name.clone(), log_num, log_st.clone())>"日志"</button>
                                                                })}
                                                                <button class="op-btn" on:click=move |_| ctx.open_history(j2.clone())>"历史"</button>
                                                                {admin.then(|| view! { <button class="op-btn" on:click=move |_| ctx.open_job_drawer(Some(j3.clone()))>"编辑"</button> })}
                                                            </div>
                                                        </div>
                                                    </td>
                                                </tr>
                                            }
                                        }).collect_view()}
                                    </tbody>
                                </table>
                            </div>
                        </div>
                    }.into_any()
                } else {
                    view! {
                        <div class="job-grid">
                            {list.into_iter().map(|item| {
                                let st = job_effective_status(&item);
                                let pill = if item.active_build_id.is_some() {
                                    "构建中".to_string()
                                } else if let Some(ref b) = item.last_build {
                                    format!("#{} {}", b.build_number, status_label(b.status.as_str()))
                                } else {
                                    status_label(st).to_string()
                                };
                                let j1 = item.job.clone();
                                let j2 = item.job.clone();
                                let j3 = item.job.clone();
                                let j4 = item.job.clone();
                                let j_log = item.job.clone();
                                let log_target = item.active_build_id.or_else(|| item.last_build.as_ref().map(|b| b.id));
                                let log_num = if item.active_build_id.is_some() { None } else { item.last_build.as_ref().map(|b| b.build_number) };
                                let log_st = st.to_string();
                                let desc = if !item.job.description.is_empty() {
                                    item.job.description.trim_start_matches('#').trim().to_string()
                                } else {
                                    item.job.git_url.clone().unwrap_or_else(|| "纯 Shell / 运维脚本".to_string())
                                };
                                let last_info = item.last_build.as_ref().map(|b| format!("{} · {}", b.triggered_by, fmt_rel_time(&b.created_at.to_rfc3339()))).unwrap_or_else(|| "尚未执行过构建".to_string());
                                let last_dur = item.last_build.as_ref().map(|b| fmt_duration(b.duration_ms)).unwrap_or_default();
                                view! {
                                    <article class=if item.job.enabled { "job-card" } else { "job-card is-disabled" }>
                                        <div class="job-card-head">
                                            <div class="job-title-wrap">
                                                <div class="job-title" title=item.job.name.clone()>{item.job.name.clone()}</div>
                                                <div class="job-desc" title=desc.clone()>{desc.clone()}</div>
                                            </div>
                                            <span class=format!("status-pill {st}")>{pill}</span>
                                        </div>
                                        <PipelineChain job=item.job.clone() status=st.to_string() />
                                        <div class="job-meta-row">
                                            <span class=format!("meta-chip kind-{}", job_kind_str(item.job.kind))>{job_kind_str(item.job.kind)}</span>
                                            {parse_job_views(&item.job.view_name).into_iter().map(|single_v| {
                                                let j_click = j4.clone();
                                                let v_arg = single_v.clone();
                                                view! {
                                                    <span
                                                        class=if admin { "meta-chip view-chip editable" } else { "meta-chip view-chip" }
                                                        on:click=move |_| if admin { ctx.open_views_drawer(Some(j_click.id), v_arg.clone()); }
                                                    >{single_v}</span>
                                                }
                                            }).collect_view()}
                                            {item.job.git_url.as_ref().map(|_| view! { <span class="meta-chip">{item.job.git_branch.clone()}</span> })}
                                            {item.job.git_url.as_deref().and_then(|u| extract_git_https_host(u).map(|h| (u.to_string(), h))).map(|(url, host)| {
                                                view! {
                                                    {move || {
                                                        if !ctx.git_auth_loaded.get() {
                                                            return ().into_any();
                                                        }
                                                        let ga = ctx.git_auth.get();
                                                        if git_auth_matches_host(&ga.host, ga.has_token, &url) {
                                                            ().into_any()
                                                        } else {
                                                            let tip = format!("该 HTTPS 仓库 ({host}) 尚未匹配到 Git 凭据");
                                                            view! { <span class="meta-chip cred-warn" title=tip>"缺凭据"</span> }.into_any()
                                                        }
                                                    }}
                                                }
                                            })}
                                            {(!item.job.params.is_empty()).then(|| view! { <span class="meta-chip">{format!("参数 {}", item.job.params.len())}</span> })}
                                            {item.job.ssh_target_id.map(|_| view! { <span class="meta-chip">"SSH"</span> })}
                                        </div>
                                        <div class="job-last-row">
                                            <span>{last_info}</span>
                                            <span class="mono">{last_dur}</span>
                                        </div>
                                        <div class="job-actions">
                                            {let j1_id = item.job.id; view! {
                                            <button
                                                class=move || if ctx.armed_build_job.get() == Some(j1_id) { "btn warn sm" } else { "btn primary sm" }
                                                disabled=!item.job.enabled
                                                on:click=move |_| ctx.arm_or_trigger_build(j1.clone())
                                            >{move || if ctx.armed_build_job.get() == Some(j1_id) { "确认构建?" } else { "立即构建" }}</button>
                                            }}
                                            {log_target.map(|bid| view! {
                                                <button class="btn ghost sm" on:click=move |_| ctx.open_log(bid, Some(j_log.id), j_log.name.clone(), log_num, log_st.clone())>"日志"</button>
                                            })}
                                            <button class="btn ghost sm" on:click=move |_| ctx.open_history(j2.clone())>"历史"</button>
                                            <div class="spacer"></div>
                                            {admin.then(|| view! {
                                                <button class="icon-btn" title="编辑任务" on:click=move |_| ctx.open_job_drawer(Some(j3.clone()))>
                                                    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8">
                                                        <path d="M12 20h9M16.5 3.5a2.1 2.1 0 013 3L7 19l-4 1 1-4L16.5 3.5z"/>
                                                    </svg>
                                                </button>
                                            })}
                                        </div>
                                    </article>
                                }
                            }).collect_view()}
                        </div>
                    }.into_any()
                }
            }}
        </section>
    }
}

#[component]
fn ActivityPage(ctx: AppCtx) -> impl IntoView {
    view! {
        <section class="page">
            <div class="page-head">
                <div><h2>"全局构建活动"</h2><p class="muted">"最近 60 条构建记录，点击任意行查看实时或历史日志"</p></div>
                <div class="spacer"></div>
                <select class="select-sm" prop:value=move || ctx.activity_filter.get() on:change=move |ev| ctx.activity_filter.set(event_target_value(&ev))>
                    <option value="all">"全部状态"</option>
                    <option value="running">"运行中"</option>
                    <option value="queued">"队列中"</option>
                    <option value="success">"成功"</option>
                    <option value="failed">"失败"</option>
                    <option value="aborted">"已取消"</option>
                </select>
            </div>
            <div class="panel">
                <div class="table-wrap">
                    <table class="data-table">
                        <thead><tr><th>"状态"</th><th>"任务"</th><th>"编号"</th><th>"分支 / 提交"</th><th>"触发来源"</th><th>"耗时"</th><th>"时间"</th><th class="right">"操作"</th></tr></thead>
                        <tbody>
                            {move || {
                                let af = ctx.activity_filter.get();
                                let q = ctx.search.get().trim().to_ascii_lowercase();
                                let list: Vec<_> = ctx.builds.get().into_iter().filter(|b| {
                                    if af != "all" && b.status.as_str() != af { return false; }
                                    if !q.is_empty() && !format!("{} {} {}", b.job_name, b.git_branch.as_deref().unwrap_or(""), b.triggered_by).to_ascii_lowercase().contains(&q) {
                                        return false;
                                    }
                                    true
                                }).collect();
                                if list.is_empty() {
                                    return view! { <tr><td colspan="8" class="muted" style="text-align:center;padding:28px">"暂无构建活动"</td></tr> }.into_any();
                                }
                                list.into_iter().map(|b| {
                                    let bid = b.id;
                                    let jid = b.job_id;
                                    let jname = b.job_name.clone();
                                    let bnum = b.build_number;
                                    let st = b.status.as_str().to_string();
                                    let br = b.git_branch.clone().unwrap_or_else(|| "—".to_string());
                                    view! {
                                        <tr class="clickable" on:click=move |_| ctx.open_log(bid, Some(jid), jname.clone(), Some(bnum), st.clone())>
                                            <td><span class=format!("status-pill {}", b.status.as_str())>{status_label(b.status.as_str())}</span></td>
                                            <td style="font-weight:600;color:var(--text)">{b.job_name.clone()}</td>
                                            <td class="mono">{format!("#{bnum}")}</td>
                                            <td class="mono xs">{br}</td>
                                            <td class="xs">{format!("{} ({})", b.triggered_by, b.trigger_source)}</td>
                                            <td class="mono xs">{fmt_duration(b.duration_ms)}</td>
                                            <td class="xs muted">{fmt_rel_time(&b.created_at.to_rfc3339())}</td>
                                            <td class="right"><button class="btn ghost xs">"日志"</button></td>
                                        </tr>
                                    }
                                }).collect_view().into_any()
                            }}
                        </tbody>
                    </table>
                </div>
            </div>
        </section>
    }
}

#[component]
fn SshPage(ctx: AppCtx) -> impl IntoView {
    view! {
        <section class="page">
            <div class="page-head">
                <div><h2>"SSH 发布目标"</h2><p class="muted">"远程发布主机清单"</p></div>
                <div class="spacer"></div>
                <button class="btn primary sm" on:click=move |_| ctx.ssh_modal_open.set(true)>"+ 添加 SSH 目标"</button>
            </div>
            <div class="panel">
                <div class="table-wrap">
                    <table class="data-table">
                        <thead><tr><th>"名称"</th><th>"主机"</th><th>"端口"</th><th>"用户"</th><th>"认证方式"</th><th>"远程目录"</th><th class="right">"操作"</th></tr></thead>
                        <tbody>
                            {move || {
                                let list = ctx.ssh_targets.get();
                                if list.is_empty() {
                                    return view! { <tr><td colspan="7" class="muted" style="text-align:center;padding:28px">"暂无 SSH 目标"</td></tr> }.into_any();
                                }
                                list.into_iter().map(|t| {
                                    let id = t.id;
                                    let t_name = t.name.clone();
                                    let auth_cls = match t.auth_type {
                                        SshAuthType::PrivateKey => "meta-chip kind-shell",
                                        SshAuthType::Password => "meta-chip kind-frontend",
                                    };
                                    let auth_label = match t.auth_type {
                                        SshAuthType::PrivateKey => "私钥",
                                        SshAuthType::Password => "密码",
                                    };
                                    view! {
                                        <tr>
                                            <td style="font-weight:600;color:var(--text)">{t.name}</td>
                                            <td class="mono">{t.host}</td>
                                            <td class="mono">{t.port}</td>
                                            <td class="mono">{t.username}</td>
                                            <td>
                                                <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                                                    <span class=auth_cls>{auth_label}</span>
                                                    <span class="muted xs mono">{t.secret_hint}</span>
                                                </div>
                                            </td>
                                            <td class="mono xs">{if t.remote_dir.is_empty() { "—".to_string() } else { t.remote_dir }}</td>
                                            <td class="right">
                                                <div class="row-actions">
                                                    <button class="btn ghost xs" on:click=move |_| {
                                                        let tok = ctx.token.get_untracked();
                                                        let label = t_name.clone();
                                                        spawn_local(async move {
                                                            match send_json::<_, VerifySshTargetResponse>(
                                                                "POST",
                                                                &format!("/api/admin/ssh-targets/{id}/verify"),
                                                                &tok,
                                                                &serde_json::json!({}),
                                                            ).await {
                                                                Ok(res) if res.ok => {
                                                                    let d = res.detail.unwrap_or_default();
                                                                    ctx.toast(format!("{label}: {} {d}", res.message), "ok");
                                                                }
                                                                Ok(res) => {
                                                                    let d = res.detail.unwrap_or_default();
                                                                    ctx.toast(format!("{label}: {} {d}", res.message), "err");
                                                                }
                                                                Err(e) => ctx.toast(e, "err"),
                                                            }
                                                        });
                                                    }>"校验"</button>
                                                    <button class="btn danger xs" on:click=move |_| {
                                                        ctx.confirm("删除 SSH 目标", "确认删除该 SSH 目标？", "删除", true, move || {
                                                            let tok = ctx.token.get_untracked();
                                                            spawn_local(async move {
                                                                match send_empty("DELETE", &format!("/api/admin/ssh-targets/{id}"), &tok, None).await {
                                                                    Ok(()) => { ctx.toast("已删除 SSH 目标", "ok"); ctx.load_ssh(); }
                                                                    Err(e) => ctx.toast(e, "err"),
                                                                }
                                                            });
                                                        });
                                                    }>"删除"</button>
                                                </div>
                                            </td>
                                        </tr>
                                    }
                                }).collect_view().into_any()
                            }}
                        </tbody>
                    </table>
                </div>
            </div>
        </section>
    }
}

#[component]
fn UsersPage(ctx: AppCtx) -> impl IntoView {
    view! {
        <section class="page">
            <div class="page-head">
                <div><h2>"用户与 RBAC 角色"</h2><p class="muted">"精细控制普通用户与管理员的任务可见性和构建权限"</p></div>
                <div class="spacer"></div>
                <button class="btn ghost sm" on:click=move |_| { ctx.editing_role.set(None); ctx.role_modal_open.set(true); }>"+ 新增/更新角色"</button>
                <button class="btn primary sm" on:click=move |_| { ctx.editing_user.set(None); ctx.user_modal_open.set(true); }>"+ 新建用户"</button>
            </div>
            <div class="users-stack">
                <div class="panel">
                    <div class="panel-head"><strong>"用户列表"</strong></div>
                    <div class="table-wrap">
                        <table class="data-table">
                            <thead><tr><th>"用户名"</th><th>"系统角色"</th><th>"RBAC 组"</th><th>"状态"</th><th class="right">"操作"</th></tr></thead>
                            <tbody>
                                {move || {
                                    let list = ctx.users.get();
                                    if list.is_empty() {
                                        return view! { <tr><td colspan="5" class="muted" style="text-align:center;padding:24px">"暂无用户"</td></tr> }.into_any();
                                    }
                                    list.into_iter().map(|u| {
                                        let id = u.id;
                                        let u_edit = u.clone();
                                        view! {
                                            <tr>
                                                <td style="font-weight:600;color:var(--text)" class="nowrap">{u.username}</td>
                                                <td class="nowrap"><span class="meta-chip">{u.role.as_str()}</span></td>
                                                <td class="xs">{u.access_roles.into_iter().map(|r| view! { <span class="meta-chip" style="margin-right:4px">{r}</span> }).collect_view()}</td>
                                                <td class="nowrap"><span class=if u.disabled { "status-pill disabled" } else { "status-pill success" }>{if u.disabled { "禁用" } else { "正常" }}</span></td>
                                                <td class="right nowrap">
                                                    <div class="row-actions">
                                                        <button class="btn ghost xs" on:click=move |_| { ctx.editing_user.set(Some(u_edit.clone())); ctx.user_modal_open.set(true); }>"编辑"</button>
                                                        <button class="btn danger xs" on:click=move |_| {
                                                            ctx.confirm("删除用户", "确认删除该用户？该操作不可恢复。", "删除", true, move || {
                                                                let tok = ctx.token.get_untracked();
                                                                spawn_local(async move {
                                                                    match send_empty("DELETE", &format!("/api/admin/users/{id}"), &tok, None).await {
                                                                        Ok(()) => { ctx.toast("用户已删除", "ok"); ctx.load_users_and_roles(); }
                                                                        Err(e) => ctx.toast(e, "err"),
                                                                    }
                                                                });
                                                            });
                                                        }>"删除"</button>
                                                    </div>
                                                </td>
                                            </tr>
                                        }
                                    }).collect_view().into_any()
                                }}
                            </tbody>
                        </table>
                    </div>
                </div>
                <div class="panel">
                    <div class="panel-head"><strong>"RBAC 角色规则"</strong></div>
                    <div class="table-wrap">
                        <table class="data-table">
                            <thead><tr><th>"角色名"</th><th>"任务匹配正则"</th><th>"权限"</th><th>"命中数"</th><th class="right">"操作"</th></tr></thead>
                            <tbody>
                                {move || {
                                    let jobs = ctx.jobs.get();
                                    ctx.roles.get().into_iter().map(|r| {
                                        let r_edit = r.clone();
                                        let perms = [
                                            if r.can_build { "构建" } else { "" },
                                            if r.can_cancel { "取消" } else { "" },
                                            if r.can_edit { "编辑" } else { "" },
                                        ].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/");
                                        let hits = match count_pattern_matches(&r.job_pattern, &jobs) {
                                            Ok(n) => n.to_string(),
                                            Err(e) => e.to_string(),
                                        };
                                        let pat = r.job_pattern.clone();
                                        view! {
                                            <tr>
                                                <td style="font-weight:600;color:var(--text)" class="nowrap">{r.name}</td>
                                                <td class="mono xs table-desc" title=pat.clone()>{pat.clone()}</td>
                                                <td class="xs nowrap">{if perms.is_empty() { "只读".to_string() } else { perms }}</td>
                                                <td class="mono xs nowrap">{hits}</td>
                                                <td class="right nowrap"><button class="btn ghost xs" on:click=move |_| { ctx.editing_role.set(Some(r_edit.clone())); ctx.role_modal_open.set(true); }>"编辑"</button></td>
                                            </tr>
                                        }
                                    }).collect_view()
                                }}
                            </tbody>
                        </table>
                    </div>
                </div>
            </div>
        </section>
    }
}

#[component]
fn SettingsPage(ctx: AppCtx) -> impl IntoView {
    let import_path = RwSignal::new("/data/jenkins".to_string());
    let import_overwrite = RwSignal::new(false);
    let init_ga = ctx.git_auth.get_untracked();
    let git_host_input = RwSignal::new(init_ga.host);
    let git_user_input = RwSignal::new(init_ga.username);
    let git_token_input = RwSignal::new(String::new());
    let git_verify_busy = RwSignal::new(false);
    let git_verify_result = RwSignal::new(Option::<GitAuthVerifyResponse>::None);

    // Sync local inputs once when server returns initial git auth status and inputs are untouched.
    let git_inputs_dirty = RwSignal::new(false);
    Effect::new(move |_| {
        let ga = ctx.git_auth.get();
        if !git_inputs_dirty.get_untracked() {
            git_host_input.set(ga.host);
            git_user_input.set(ga.username);
        }
    });

    let run_verify = move |host: String, username: String, token: String| {
        let tok = ctx.token.get_untracked();
        git_verify_busy.set(true);
        let req = GitAuthVerifyRequest {
            host,
            username,
            token,
            test_repo_url: String::new(),
        };
        spawn_local(async move {
            match send_json::<_, GitAuthVerifyResponse>("POST", "/api/admin/git-auth/verify", &tok, &req).await {
                Ok(res) => {
                    if res.ok {
                        ctx.toast(res.message.clone(), "ok");
                    } else {
                        ctx.toast(res.message.clone(), "err");
                    }
                    git_verify_result.set(Some(res));
                }
                Err(e) => {
                    ctx.toast(format!("校验请求失败：{e}"), "err");
                    git_verify_result.set(Some(GitAuthVerifyResponse {
                        ok: false,
                        method: "error".to_string(),
                        host: String::new(),
                        account: None,
                        message: e,
                    }));
                }
            }
            git_verify_busy.set(false);
        });
    };

    view! {
        <section class="page">
            <div class="page-head">
                <div><h2>"通知、凭据与导入"</h2><p class="muted">"配置 GitLab 访问令牌、多通知渠道（企微 / Webhook）及 Jenkins 任务导入"</p></div>
                <div class="spacer"></div>
                <button class="btn primary sm" on:click=move |_| { ctx.editing_channel.set(None); ctx.notify_modal_open.set(true); }>"+ 添加通知渠道"</button>
            </div>

            <form class="panel form-pad" style="margin-bottom:14px" on:submit=move |ev: leptos::ev::SubmitEvent| {
                ev.prevent_default();
                let raw_host = git_host_input.get_untracked();
                let norm_host = normalize_git_host(&raw_host);
                let user = git_user_input.get_untracked().trim().to_string();
                let token_val = git_token_input.get_untracked();
                let req = UpdateGitAuthRequest {
                    host: norm_host.clone(),
                    username: user.clone(),
                    token: token_val.clone(),
                    clear_token: false,
                };
                let tok = ctx.token.get_untracked();
                spawn_local(async move {
                    match send_json::<_, GitAuthStatus>("PUT", "/api/admin/git-auth", &tok, &req).await {
                        Ok(status) => {
                            let h = status.host.clone();
                            let u = status.username.clone();
                            let has_tok = status.has_token;
                            git_host_input.set(h.clone());
                            git_user_input.set(u.clone());
                            git_inputs_dirty.set(false);
                            ctx.git_auth.set(status);
                            ctx.git_auth_loaded.set(true);
                            git_token_input.set(String::new());
                            ctx.toast("Git 凭据已保存，正在校验连通性…", "ok");
                            if has_tok {
                                run_verify(h, u, String::new());
                            }
                        }
                        Err(e) => ctx.toast(e, "err"),
                    }
                });
            }>
                <div class="panel-head flush">
                    <strong>"Git 凭据 / GitLab 令牌"</strong>
                    <div class="spacer"></div>
                    <span class=move || if ctx.git_auth.get().has_token { "status-pill success" } else { "status-pill disabled" }>
                        {move || if ctx.git_auth.get().has_token { "已配置令牌" } else { "未配置令牌" }}
                    </span>
                </div>

                {move || {
                    let ga = ctx.git_auth.get();
                    let total_https = ctx.jobs.get().iter().filter(|j| j.job.git_url.as_deref().and_then(extract_git_https_host).is_some()).count();
                    let display_host = if ga.host.trim().is_empty() {
                        "所有 HTTPS 仓库".to_string()
                    } else {
                        ga.host.clone()
                    };
                    let display_user = if ga.username.trim().is_empty() {
                        "oauth2 (默认)".to_string()
                    } else {
                        ga.username.clone()
                    };
                    let range_cls = if ga.has_token && ga.matched_jobs > 0 { "cred-val ok" } else { "cred-val" };
                    view! {
                        <div class="cred-summary">
                            <div class="cred-item">
                                <span class="cred-label">"登录网站"</span>
                                <span class="cred-val mono">{display_host}</span>
                            </div>
                            <div class="cred-item">
                                <span class="cred-label">"登录账号"</span>
                                <span class="cred-val mono">{display_user}</span>
                            </div>
                            <div class="cred-item">
                                <span class="cred-label">"应用范围"</span>
                                <span class=range_cls>
                                    {format!("{} / {} 个 HTTPS 构建流", ga.matched_jobs, total_https)}
                                </span>
                            </div>
                        </div>
                    }
                }}

                <div class="form-grid three">
                    <div class="field">
                        <label>"GitLab 网站 / 主机（自动提取域名，留空适用全部）"</label>
                        <input placeholder="gitlab.example.com" prop:value=move || git_host_input.get() on:input=move |ev| { git_inputs_dirty.set(true); git_host_input.set(event_target_value(&ev)); } />
                    </div>
                    <div class="field">
                        <label>"账号 / 用户名（PAT 推荐 oauth2）"</label>
                        <input placeholder="oauth2 或 GitLab 账号" prop:value=move || git_user_input.get() on:input=move |ev| { git_inputs_dirty.set(true); git_user_input.set(event_target_value(&ev)); } />
                    </div>
                    <div class="field">
                        <label>"Access Token / 密码（留空保持原值）"</label>
                        <input type="password" placeholder="glpat-... 或密码" prop:value=move || git_token_input.get() on:input=move |ev| git_token_input.set(event_target_value(&ev)) />
                    </div>
                </div>

                {move || git_verify_result.get().map(|res| {
                    let cls = if res.ok { "cred-verify ok" } else { "cred-verify err" };
                    let badge = if res.ok { "校验通过" } else { "校验失败" };
                    let method_txt = match res.method.as_str() {
                        "gitlab-api" => "GitLab API",
                        "git-ls-remote" => "git ls-remote",
                        _ => "检测",
                    };
                    let acct = res.account.unwrap_or_default();
                    view! {
                        <div class=cls>
                            <span class="cred-verify-badge">{badge}</span>
                            <span class="mono xs">{format!("[{method_txt}]")}</span>
                            {(!res.host.is_empty()).then(|| view! { <span class="mono xs">{res.host}</span> })}
                            {(!acct.is_empty()).then(|| view! { <span class="mono xs">{format!("账号: {acct}")}</span> })}
                            <span>{res.message}</span>
                        </div>
                    }
                })}

                <div class="form-actions">
                    <Show when=move || ctx.git_auth.get().has_token>
                        <button type="button" class="btn danger sm" on:click=move |_| {
                            ctx.confirm("清空 Git 令牌", "确认清空已保存的 GitLab 访问令牌？", "清空", true, move || {
                                let req = UpdateGitAuthRequest {
                                    host: normalize_git_host(&git_host_input.get_untracked()),
                                    username: git_user_input.get_untracked().trim().to_string(),
                                    token: String::new(),
                                    clear_token: true,
                                };
                                let tok = ctx.token.get_untracked();
                                spawn_local(async move {
                                    match send_json::<_, GitAuthStatus>("PUT", "/api/admin/git-auth", &tok, &req).await {
                                        Ok(status) => {
                                            git_inputs_dirty.set(false);
                                            git_verify_result.set(None);
                                            ctx.git_auth.set(status);
                                            ctx.git_auth_loaded.set(true);
                                            ctx.toast("已清空 Git 令牌", "ok");
                                        }
                                        Err(e) => ctx.toast(e, "err"),
                                    }
                                });
                            });
                        }>"清空令牌"</button>
                    </Show>
                    <button
                        type="button"
                        class="btn ghost sm"
                        disabled=move || git_verify_busy.get()
                        on:click=move |_| {
                            run_verify(
                                git_host_input.get_untracked(),
                                git_user_input.get_untracked(),
                                git_token_input.get_untracked(),
                            );
                        }
                    >{move || if git_verify_busy.get() { "校验中…" } else { "校验连通性" }}</button>
                    <button type="submit" class="btn primary sm" disabled=move || git_verify_busy.get()>"保存并校验"</button>
                </div>
            </form>
            <div class="panel" style="margin-bottom:14px">
                <div class="panel-head"><strong>"通知渠道列表"</strong><span class="muted xs">"任务未指定渠道时自动使用已启用的默认渠道"</span></div>
                <div class="table-wrap">
                    <table class="data-table">
                        <thead><tr><th>"名称"</th><th>"类型"</th><th>"Webhook 地址"</th><th>"默认"</th><th>"状态"</th><th class="right">"操作"</th></tr></thead>
                        <tbody>
                            {move || {
                                let list = ctx.notify_channels.get();
                                if list.is_empty() {
                                    return view! { <tr><td colspan="6" class="muted" style="text-align:center;padding:24px">"暂无通知渠道"</td></tr> }.into_any();
                                }
                                list.into_iter().map(|c| {
                                    let id = c.id;
                                    let c_edit = c.clone();
                                    view! {
                                        <tr>
                                            <td style="font-weight:600;color:var(--text)">{c.name}</td>
                                            <td><span class="meta-chip">{c.kind.as_str()}</span></td>
                                            <td class="mono xs table-desc" title=c.webhook_url.clone()>{c.webhook_url.clone()}</td>
                                            <td>{if c.is_default { view! { <span class="status-pill running">"默认"</span> }.into_any() } else { view! { <span class="muted xs">"—"</span> }.into_any() }}</td>
                                            <td><span class=if c.enabled { "status-pill success" } else { "status-pill disabled" }>{if c.enabled { "启用" } else { "停用" }}</span></td>
                                            <td class="right">
                                                <div class="row-actions">
                                                    <button class="btn ghost xs" on:click=move |_| {
                                                        let tok = ctx.token.get_untracked();
                                                        spawn_local(async move {
                                                            match send_empty("POST", &format!("/api/admin/notify-channels/{id}/test"), &tok, None).await {
                                                                Ok(()) => ctx.toast("测试消息已发送", "ok"),
                                                                Err(e) => ctx.toast(e, "err"),
                                                            }
                                                        });
                                                    }>"测试"</button>
                                                    <button class="btn ghost xs" on:click=move |_| { ctx.editing_channel.set(Some(c_edit.clone())); ctx.notify_modal_open.set(true); }>"编辑"</button>
                                                    <button class="btn danger xs" on:click=move |_| {
                                                        ctx.confirm("删除渠道", "确认删除该通知渠道？", "删除", true, move || {
                                                            let tok = ctx.token.get_untracked();
                                                            spawn_local(async move {
                                                                match send_empty("DELETE", &format!("/api/admin/notify-channels/{id}"), &tok, None).await {
                                                                    Ok(()) => { ctx.toast("通知渠道已删除", "ok"); ctx.load_settings(); }
                                                                    Err(e) => ctx.toast(e, "err"),
                                                                }
                                                            });
                                                        });
                                                    }>"删除"</button>
                                                </div>
                                            </td>
                                        </tr>
                                    }
                                }).collect_view().into_any()
                            }}
                        </tbody>
                    </table>
                </div>
            </div>

            <div class="two-col">
                <form class="panel form-pad" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let cfg = ctx.wechat_cfg.get_untracked();
                    let tok = ctx.token.get_untracked();
                    spawn_local(async move {
                        let raw = serde_json::to_string(&cfg).unwrap_or_default();
                        match send_empty("PUT", "/api/admin/wechat", &tok, Some(raw)).await {
                            Ok(()) => ctx.toast("基础设置已保存", "ok"),
                            Err(e) => ctx.toast(e, "err"),
                        }
                    });
                }>
                    <div class="panel-head flush"><strong>"全局基础设置（兼容旧默认企微）"</strong></div>
                    <label class="switch-row">
                        <input type="checkbox" prop:checked=move || ctx.wechat_cfg.get().enabled on:change=move |ev| ctx.wechat_cfg.update(|c| c.enabled = event_target_checked(&ev)) />
                        <span>"无默认渠道时启用旧版默认企微 Webhook"</span>
                    </label>
                    <div class="field">
                        <label>"旧版默认 Webhook URL"</label>
                        <input type="url" disabled=move || !ctx.wechat_cfg.get().enabled placeholder="https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=..." prop:value=move || ctx.wechat_cfg.get().default_webhook on:input=move |ev| ctx.wechat_cfg.update(|c| c.default_webhook = event_target_value(&ev)) />
                    </div>
                    <div class="field">
                        <label>"控制台公网访问地址"</label>
                        <input type="url" placeholder=origin() prop:value=move || ctx.wechat_cfg.get().public_base_url on:input=move |ev| ctx.wechat_cfg.update(|c| c.public_base_url = event_target_value(&ev)) />
                    </div>
                    <div class="form-actions"><button type="submit" class="btn primary">"保存基础设置"</button></div>
                </form>

                <form class="panel form-pad" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let req = ImportJenkinsRequest {
                        jenkins_home: import_path.get_untracked().trim().to_string(),
                        overwrite: import_overwrite.get_untracked(),
                    };
                    let tok = ctx.token.get_untracked();
                    ctx.import_result.set(Some("正在扫描并导入 Jenkins 任务...".to_string()));
                    spawn_local(async move {
                        match send_json::<_, ImportJenkinsResponse>("POST", "/api/admin/import-jenkins", &tok, &req).await {
                            Ok(res) => {
                                let summary = format!("导入完成：成功 {} · 跳过 {} · 错误 {}", res.imported.len(), res.skipped.len(), res.errors.len());
                                ctx.import_result.set(Some(summary.clone()));
                                ctx.toast(summary, "ok");
                                ctx.refresh_core();
                            }
                            Err(e) => {
                                ctx.import_result.set(Some(format!("导入失败：{e}")));
                                ctx.toast(e, "err");
                            }
                        }
                    });
                }>
                    <div class="panel-head flush"><strong>"从 Jenkins 导入 Freestyle 任务"</strong></div>
                    <p class="muted sm">"读取服务器本地 JENKINS_HOME/jobs/*/config.xml 并自动解析 Git 分支、Maven 参数、Shell 脚本与保留策略。"</p>
                    <div class="field">
                        <label>"JENKINS_HOME 路径"</label>
                        <input type="text" required prop:value=move || import_path.get() on:input=move |ev| import_path.set(event_target_value(&ev)) />
                    </div>
                    <label class="switch-row">
                        <input type="checkbox" prop:checked=move || import_overwrite.get() on:change=move |ev| import_overwrite.set(event_target_checked(&ev)) />
                        <span>"覆盖已存在的同名任务"</span>
                    </label>
                    <div class="form-actions"><button type="submit" class="btn primary">"开始导入"</button></div>
                    {move || ctx.import_result.get().map(|msg| view! { <div class="import-result">{msg}</div> })}
                </form>
            </div>
        </section>
    }
}

#[component]
fn JobDrawer(ctx: AppCtx) -> impl IntoView {
    let script_expanded = RwSignal::new(false);

    let on_save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let draft = ctx.job_draft.get_untracked();
        let req = draft.to_request();
        let tok = ctx.token.get_untracked();
        spawn_local(async move {
            let res: Result<Job, String> = if let Some(id) = draft.id {
                send_json("PUT", &format!("/api/jobs/{id}"), &tok, &req).await
            } else {
                send_json("POST", "/api/jobs", &tok, &req).await
            };
            match res {
                Ok(_) => {
                    ctx.toast("任务已保存", "ok");
                    ctx.job_snapshot.set(String::new());
                    ctx.job_drawer_open.set(false);
                    ctx.refresh_core();
                }
                Err(e) => ctx.toast(e, "err"),
            }
        });
    };

    view! {
        <Show when=move || ctx.job_drawer_open.get()>
            <div class="drawer-backdrop">
                <form class="drawer wide drawer-flow" on:submit=on_save>
                    <div class="drawer-head">
                        <div class="editor-head-info">
                            <strong>{move || if ctx.job_draft.get().id.is_some() { format!("编辑任务 · {}", ctx.job_draft.get().name) } else { "新建任务".to_string() }}</strong>
                            <div class="editor-summary-strip mono">
                                {move || {
                                    let d = ctx.job_draft.get();
                                    let repo = short_repo_label(&d.git_url);
                                    let branch = if d.git_branch.trim().is_empty() { "dev".to_string() } else { d.git_branch.trim().to_string() };
                                    let ssh = if d.ssh_target_id.trim().is_empty() {
                                        "本地执行".to_string()
                                    } else {
                                        ctx.ssh_targets.get()
                                            .into_iter()
                                            .find(|t| t.id.to_string() == d.ssh_target_id)
                                            .map(|t| t.name)
                                            .unwrap_or_else(|| "SSH".to_string())
                                    };
                                    let ch = d.notify_channel_ids.len();
                                    let ch_txt = if !d.wx_notify {
                                        "静默".to_string()
                                    } else if ch == 0 {
                                        "默认通知".to_string()
                                    } else {
                                        format!("{ch} 渠道")
                                    };
                                    format!("{repo}:{branch} → {ssh} ({}) · {ch_txt} · {}s", d.kind.as_str(), d.timeout_secs)
                                }}
                            </div>
                        </div>
                        <div class="spacer"></div>
                        <Show when=move || ctx.job_draft.get().id.is_some()>
                            <button type="button" class="btn danger sm" on:click=move |_| {
                                if let Some(id) = ctx.job_draft.get_untracked().id {
                                    ctx.confirm("删除任务", "确定删除该任务？该操作不可恢复。", "删除", true, move || {
                                        let tok = ctx.token.get_untracked();
                                        spawn_local(async move {
                                            match send_empty("DELETE", &format!("/api/jobs/{id}"), &tok, None).await {
                                                Ok(()) => {
                                                    ctx.toast("任务已删除", "ok");
                                                    ctx.job_snapshot.set(String::new());
                                                    ctx.job_drawer_open.set(false);
                                                    ctx.refresh_core();
                                                }
                                                Err(e) => ctx.toast(e, "err"),
                                            }
                                        });
                                    });
                                }
                            }>"删除任务"</button>
                        </Show>
                        <button type="button" class="icon-btn" on:click=move |_| ctx.request_close_job_drawer()>"✕"</button>
                    </div>
                    <div class="drawer-body">
                        <div class="form-section flow-section">
                            <div class="section-title">"基础信息"</div>
                            <div class="form-grid">
                                <div class="field"><label>"任务名称 *"</label><input required placeholder="如: xiaoli-module-ai" prop:value=move || ctx.job_draft.get().name on:input=move |ev| ctx.job_draft.update(|d| d.name = event_target_value(&ev)) /></div>
                                <div class="field">
                                    <label>"所属视图（点击胶囊多选或输入新视图）"</label>
                                    <div class="quick-chips view-chip-row">
                                        {move || {
                                            let cur_raw = ctx.job_draft.get().view_name;
                                            let cur_views = parse_job_views(&cur_raw);
                                            unique_views(&ctx.jobs.get()).into_iter().map(|v| {
                                                let selected = cur_views.iter().any(|x| x == &v);
                                                let vc = v.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=if selected { "quick-chip active" } else { "quick-chip" }
                                                        on:click=move |_| ctx.job_draft.update(|d| d.view_name = toggle_job_view(&d.view_name, &vc))
                                                    >{if selected { format!("✓ {v}") } else { v }}</button>
                                                }
                                            }).collect_view()
                                        }}
                                    </div>
                                    <input placeholder="逗号分隔视图名，如: kunpeng, 常用" prop:value=move || ctx.job_draft.get().view_name on:input=move |ev| ctx.job_draft.update(|d| d.view_name = event_target_value(&ev)) />
                                </div>
                                <div class="field">
                                    <label>"任务类型"</label>
                                    <select prop:value=move || ctx.job_draft.get().kind.as_str() on:change=move |ev| ctx.job_draft.update(|d| d.kind = JobKind::parse(&event_target_value(&ev)))>
                                        <option value="maven">"Maven 微服务"</option>
                                        <option value="frontend">"Frontend / Node / 小程序"</option>
                                        <option value="shell">"Shell 运维脚本"</option>
                                    </select>
                                </div>
                                <div class="field"><label>"状态"</label><label class="switch-row compact"><input type="checkbox" prop:checked=move || ctx.job_draft.get().enabled on:change=move |ev| ctx.job_draft.update(|d| d.enabled = event_target_checked(&ev)) /><span>"启用该任务"</span></label></div>
                                <div class="field full"><label>"描述备注"</label><input placeholder="简短描述流水线用途" prop:value=move || ctx.job_draft.get().description on:input=move |ev| ctx.job_draft.update(|d| d.description = event_target_value(&ev)) /></div>
                            </div>
                        </div>

                        <div class="form-section flow-section">
                            <div class="section-title">"源码与构建"</div>
                            <div class="form-grid">
                                <div class="field full">
                                    <label>"Git 仓库地址"</label>
                                    <input placeholder="https://git.example.com/group/repo.git" prop:value=move || ctx.job_draft.get().git_url on:input=move |ev| ctx.job_draft.update(|d| d.git_url = event_target_value(&ev)) />
                                    {move || {
                                        let url = ctx.job_draft.get().git_url;
                                        let Some(host) = extract_git_https_host(&url) else {
                                            return ().into_any();
                                        };
                                        if !ctx.git_auth_loaded.get() {
                                            return ().into_any();
                                        }
                                        let ga = ctx.git_auth.get();
                                        if git_auth_matches_host(&ga.host, ga.has_token, &url) {
                                            let acct = if ga.username.trim().is_empty() { "oauth2".to_string() } else { ga.username.clone() };
                                            view! {
                                                <div class="cred-hint ok">
                                                    {format!("将使用凭据：{} · 账号 {}（已配置）", host, acct)}
                                                </div>
                                            }.into_any()
                                        } else {
                                            view! {
                                                <div class="cred-hint warn">
                                                    {format!("当前仓库 ({}) 尚未匹配到 HTTPS 凭据，请前往「系统管理 → 通知与导入」配置", host)}
                                                </div>
                                            }.into_any()
                                        }
                                    }}
                                </div>
                                <div class="field"><label>"默认分支"</label><input placeholder="dev" prop:value=move || ctx.job_draft.get().git_branch on:input=move |ev| ctx.job_draft.update(|d| d.git_branch = event_target_value(&ev)) /></div>
                                <div class="field">
                                    <label>"SSH 发布目标"</label>
                                    <select prop:value=move || ctx.job_draft.get().ssh_target_id on:change=move |ev| ctx.job_draft.update(|d| d.ssh_target_id = event_target_value(&ev))>
                                        <option value="">"不发布到远程 SSH"</option>
                                        {move || ctx.ssh_targets.get().into_iter().map(|t| view! { <option value=t.id.to_string()>{format!("{} ({}:{})", t.name, t.host, t.port)}</option> }).collect_view()}
                                    </select>
                                    {move || {
                                        let tid = ctx.job_draft.get().ssh_target_id;
                                        if tid.trim().is_empty() {
                                            return ().into_any();
                                        }
                                        ctx.ssh_targets.get()
                                            .into_iter()
                                            .find(|t| t.id.to_string() == tid)
                                            .map(|t| view! {
                                                <div class="ssh-target-badge mono">
                                                    {format!("{}@{}:{}", t.username, t.host, t.port)}
                                                </div>
                                            })
                                            .into_any()
                                    }}
                                </div>
                                <Show when=move || ctx.job_draft.get().kind == JobKind::Maven || !ctx.job_draft.get().maven_args.is_empty()>
                                    <div class="field full"><label>"Maven 参数（可选）"</label><input placeholder="-B -DskipTests clean package" prop:value=move || ctx.job_draft.get().maven_args on:input=move |ev| ctx.job_draft.update(|d| d.maven_args = event_target_value(&ev)) /></div>
                                </Show>
                                <div class="field full">
                                    <div class="script-toolbar">
                                        <label>"Shell 构建脚本 *"</label>
                                        <div class="script-templates">
                                            {SCRIPT_TEMPLATES.iter().map(|(label, tpl)| {
                                                let tpl_s = tpl.to_string();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class="quick-chip"
                                                        on:click=move |_| {
                                                            let snippet = tpl_s.clone();
                                                            ctx.job_draft.update(|d| {
                                                                if d.shell_script.trim().is_empty() {
                                                                    d.shell_script = snippet;
                                                                } else {
                                                                    if !d.shell_script.ends_with('\n') {
                                                                        d.shell_script.push('\n');
                                                                    }
                                                                    d.shell_script.push('\n');
                                                                    d.shell_script.push_str(&snippet);
                                                                }
                                                            });
                                                        }
                                                    >{format!("+ {label}")}</button>
                                                }
                                            }).collect_view()}
                                            <button
                                                type="button"
                                                class="quick-chip"
                                                on:click=move |_| script_expanded.update(|v| *v = !*v)
                                            >{move || if script_expanded.get() { "收起编辑器" } else { "展开全高" }}</button>
                                        </div>
                                    </div>
                                    <textarea
                                        class=move || if script_expanded.get() { "code-input script-area expanded" } else { "code-input script-area" }
                                        rows="6"
                                        required
                                        placeholder="set -euo pipefail&#10;..."
                                        prop:value=move || ctx.job_draft.get().shell_script
                                        on:input=move |ev| ctx.job_draft.update(|d| d.shell_script = event_target_value(&ev))
                                    ></textarea>
                                    <div class="script-lint-row">
                                        {move || {
                                            let script = ctx.job_draft.get().shell_script;
                                            let findings = lint_shell_script(&script);
                                            if script.trim().is_empty() {
                                                return ().into_any();
                                            }
                                            if findings.is_empty() {
                                                view! { <span class="lint-badge ok">"✓ 静态检查通过"</span> }.into_any()
                                            } else {
                                                findings.into_iter().map(|f| {
                                                    let cls = match f.level {
                                                        LintLevel::Danger => "lint-badge danger",
                                                        LintLevel::Warn => "lint-badge warn",
                                                    };
                                                    view! { <span class=cls>{f.msg}</span> }
                                                }).collect_view().into_any()
                                            }
                                        }}
                                    </div>
                                </div>
                            </div>
                        </div>

                        <div class="form-section flow-section">
                            <div class="section-title-row">
                                <span class="section-title">"构建参数"</span>
                                <button type="button" class="btn ghost xs" on:click=move |_| ctx.job_draft.update(|d| d.params.push(JobParam { name: String::new(), default_value: String::new(), description: String::new() }))>"+ 添加参数"</button>
                            </div>
                            <div class="params-editor">
                                {move || (0..ctx.job_draft.get().params.len()).map(|idx| view! {
                                    <div class="param-row">
                                        <input placeholder="参数名" prop:value=move || ctx.job_draft.get().params.get(idx).map(|p| p.name.clone()).unwrap_or_default() on:input=move |ev| ctx.job_draft.update(|d| if let Some(p) = d.params.get_mut(idx) { p.name = event_target_value(&ev); }) />
                                        <input placeholder="默认值" prop:value=move || ctx.job_draft.get().params.get(idx).map(|p| p.default_value.clone()).unwrap_or_default() on:input=move |ev| ctx.job_draft.update(|d| if let Some(p) = d.params.get_mut(idx) { p.default_value = event_target_value(&ev); }) />
                                        <input placeholder="说明" prop:value=move || ctx.job_draft.get().params.get(idx).map(|p| p.description.clone()).unwrap_or_default() on:input=move |ev| ctx.job_draft.update(|d| if let Some(p) = d.params.get_mut(idx) { p.description = event_target_value(&ev); }) />
                                        <button type="button" class="icon-btn" on:click=move |_| ctx.job_draft.update(|d| if idx < d.params.len() { d.params.remove(idx); })>"✕"</button>
                                    </div>
                                }).collect_view()}
                            </div>
                        </div>

                        <div class="form-section flow-section">
                            <div class="section-title">"保留策略与通知"</div>
                            <div class="form-grid three">
                                <div class="field"><label>"保留天数"</label><input type="number" prop:value=move || ctx.job_draft.get().days_to_keep.to_string() on:input=move |ev| ctx.job_draft.update(|d| d.days_to_keep = event_target_value(&ev).parse().unwrap_or(7)) /></div>
                                <div class="field"><label>"保留份数"</label><input type="number" prop:value=move || ctx.job_draft.get().num_to_keep.to_string() on:input=move |ev| ctx.job_draft.update(|d| d.num_to_keep = event_target_value(&ev).parse().unwrap_or(10)) /></div>
                                <div class="field"><label>"超时秒数"</label><input type="number" prop:value=move || ctx.job_draft.get().timeout_secs.to_string() on:input=move |ev| ctx.job_draft.update(|d| d.timeout_secs = event_target_value(&ev).parse().unwrap_or(1800)) /></div>
                                <div class="field full"><label class="switch-row compact"><input type="checkbox" prop:checked=move || ctx.job_draft.get().wx_notify on:change=move |ev| ctx.job_draft.update(|d| d.wx_notify = event_target_checked(&ev)) /><span>"构建完成后发送通知"</span></label></div>
                                <div class="field full">
                                    <label>"指定通知渠道（可多选；都不勾选则使用默认渠道）"</label>
                                    <div class="channel-picker">
                                        {move || {
                                            let channels = ctx.notify_channels.get();
                                            if channels.is_empty() {
                                                return view! { <span class="muted xs">"暂无通知渠道，请在「系统管理 → 通知与导入」中添加"</span> }.into_any();
                                            }
                                            channels.into_iter().map(|c| {
                                                let cid = c.id;
                                                view! {
                                                    <label class="channel-opt">
                                                        <input type="checkbox" class="chk-dark"
                                                            prop:checked=move || ctx.job_draft.get().notify_channel_ids.contains(&cid)
                                                            on:change=move |ev| ctx.job_draft.update(|d| {
                                                                if event_target_checked(&ev) { d.notify_channel_ids.insert(cid); } else { d.notify_channel_ids.remove(&cid); }
                                                            })
                                                        />
                                                        <span>{c.name}</span>
                                                        <span class="muted xs">{c.kind.as_str()}</span>
                                                    </label>
                                                }
                                            }).collect_view().into_any()
                                        }}
                                    </div>
                                </div>
                                <div class="field full"><label>"任务独立企微 Webhook（可选）"</label><input type="url" placeholder="https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=..." prop:value=move || ctx.job_draft.get().wx_webhook on:input=move |ev| ctx.job_draft.update(|d| d.wx_webhook = event_target_value(&ev)) /></div>
                            </div>
                        </div>
                    </div>
                    <div class="drawer-foot">
                        <div class="diff-preview">
                            {move || {
                                let snap = ctx.job_snapshot.get();
                                let cur = ctx.job_draft.get().to_request();
                                let changed = diff_job_requests(&snap, &cur);
                                if changed.is_empty() {
                                    view! { <span class="diff-pill clean">"未改动"</span> }.into_any()
                                } else {
                                    view! {
                                        <span class="diff-pill dirty">
                                            {format!("已改 {} 项：{}", changed.len(), changed.join(" · "))}
                                        </span>
                                    }.into_any()
                                }
                            }}
                        </div>
                        <div class="spacer"></div>
                        <button type="button" class="btn ghost" on:click=move |_| ctx.request_close_job_drawer()>"取消"</button>
                        <button type="submit" class="btn primary">"保存任务"</button>
                    </div>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn ViewsDrawer(ctx: AppCtx) -> impl IntoView {
    let batch_filter = RwSignal::new(String::new());
    view! {
        <Show when=move || ctx.views_drawer_open.get()>
            <div class="drawer-backdrop">
                <div class="drawer wide">
                    <div class="drawer-head">
                        <div><strong>"管理视图与批量归类"</strong><div class="muted xs">"重命名、删除视图或勾选任务批量移动"</div></div>
                        <div class="spacer"></div>
                        <button type="button" class="icon-btn" on:click=move |_| ctx.views_drawer_open.set(false)>"✕"</button>
                    </div>
                    <div class="drawer-body">
                        <div class="form-section">
                            <div class="section-title">"现有视图"</div>
                            <div class="views-list">
                                {move || {
                                    let jobs = ctx.jobs.get();
                                    unique_views(&jobs).into_iter().map(|v| {
                                        let count = jobs.iter().filter(|x| job_in_view(&x.job.view_name, &v)).count();
                                        let edit_val = RwSignal::new(v.clone());
                                        let from_r = v.clone();
                                        let from_d = v.clone();
                                        view! {
                                            <div class="view-rename-row">
                                                <input type="text" prop:value=move || edit_val.get() on:input=move |ev| edit_val.set(event_target_value(&ev)) />
                                                <span class="muted xs mono">{format!("{count} 个任务")}</span>
                                                <button type="button" class="btn ghost xs" on:click=move |_| {
                                                    let to = edit_val.get_untracked().trim().to_string();
                                                    let from = from_r.clone();
                                                    if to.is_empty() || to == from { return; }
                                                    let tok = ctx.token.get_untracked();
                                                    spawn_local(async move {
                                                        let req = RenameViewRequest { from: from.clone(), to: to.clone() };
                                                        match send_json::<_, serde_json::Value>("POST", "/api/admin/views/rename", &tok, &req).await {
                                                            Ok(_) => {
                                                                ctx.toast(format!("已重命名为「{to}」"), "ok");
                                                                if ctx.view.get_untracked() == from { ctx.view.set(to); }
                                                                ctx.refresh_core();
                                                            }
                                                            Err(e) => ctx.toast(e, "err"),
                                                        }
                                                    });
                                                }>"重命名"</button>
                                                <button type="button" class="btn danger xs" on:click=move |_| {
                                                    let from = from_d.clone();
                                                    let fallback = if from == "ungrouped" { "ops" } else { "ungrouped" }.to_string();
                                                    let msg = format!("确定删除视图「{from}」？该视图下的 {count} 个任务将移至「{fallback}」。");
                                                    ctx.confirm("删除视图", msg, "删除视图", true, move || {
                                                        let tok = ctx.token.get_untracked();
                                                        spawn_local(async move {
                                                            let req = RenameViewRequest { from: from.clone(), to: fallback.clone() };
                                                            match send_json::<_, serde_json::Value>("POST", "/api/admin/views/rename", &tok, &req).await {
                                                                Ok(_) => {
                                                                    ctx.toast(format!("已删除视图「{from}」"), "ok");
                                                                    if ctx.view.get_untracked() == from { ctx.view.set("all".to_string()); }
                                                                    ctx.refresh_core();
                                                                }
                                                                Err(e) => ctx.toast(e, "err"),
                                                            }
                                                        });
                                                    });
                                                }>"删除"</button>
                                            </div>
                                        }
                                    }).collect_view()
                                }}
                            </div>
                        </div>
                        <div class="form-section">
                            <div class="section-title-row">
                                <span class="section-title">"批量移动任务视图"</span>
                                <span class="muted xs mono">{move || format!("已选 {} 个", ctx.batch_selected.get().len())}</span>
                            </div>
                            <div class="batch-bar">
                                <input type="text" placeholder="目标视图名" prop:value=move || ctx.batch_target_view.get() on:input=move |ev| ctx.batch_target_view.set(event_target_value(&ev)) />
                                <button type="button" class="btn ghost sm" on:click=move |_| {
                                    let all_ids: BTreeSet<Uuid> = ctx.jobs.get_untracked().into_iter().map(|x| x.job.id).collect();
                                    let cur = ctx.batch_selected.get_untracked();
                                    if cur.len() == all_ids.len() { ctx.batch_selected.set(BTreeSet::new()); } else { ctx.batch_selected.set(all_ids); }
                                }>"全选"</button>
                                <button type="button" class="btn primary sm" on:click=move |_| {
                                    let view_name = ctx.batch_target_view.get_untracked().trim().to_string();
                                    let job_ids: Vec<Uuid> = ctx.batch_selected.get_untracked().into_iter().collect();
                                    if view_name.is_empty() { ctx.toast("请输入目标视图名称", "err"); return; }
                                    if job_ids.is_empty() { ctx.toast("请先勾选至少一个任务", "err"); return; }
                                    let tok = ctx.token.get_untracked();
                                    spawn_local(async move {
                                        let req = BatchViewRequest { job_ids, view_name: view_name.clone(), append: true };
                                        match send_json::<_, serde_json::Value>("POST", "/api/admin/jobs/batch-view", &tok, &req).await {
                                            Ok(_) => {
                                                ctx.toast(format!("已加入视图「{view_name}」"), "ok");
                                                ctx.batch_selected.set(BTreeSet::new());
                                                ctx.refresh_core();
                                            }
                                            Err(e) => ctx.toast(e, "err"),
                                        }
                                    });
                                }>"+ 加入视图"</button>
                                <button type="button" class="btn ghost sm" on:click=move |_| {
                                    let view_name = ctx.batch_target_view.get_untracked().trim().to_string();
                                    let job_ids: Vec<Uuid> = ctx.batch_selected.get_untracked().into_iter().collect();
                                    if view_name.is_empty() { ctx.toast("请输入目标视图名称", "err"); return; }
                                    if job_ids.is_empty() { ctx.toast("请先勾选至少一个任务", "err"); return; }
                                    let tok = ctx.token.get_untracked();
                                    spawn_local(async move {
                                        let req = BatchViewRequest { job_ids, view_name: view_name.clone(), append: false };
                                        match send_json::<_, serde_json::Value>("POST", "/api/admin/jobs/batch-view", &tok, &req).await {
                                            Ok(_) => {
                                                ctx.toast(format!("已替换为视图「{view_name}」"), "ok");
                                                ctx.batch_selected.set(BTreeSet::new());
                                                ctx.refresh_core();
                                            }
                                            Err(e) => ctx.toast(e, "err"),
                                        }
                                    });
                                }>"替换视图"</button>
                            </div>
                            <div class="quick-chips">
                                {move || unique_views(&ctx.jobs.get()).into_iter().map(|v| {
                                    let vc = v.clone();
                                    view! { <button type="button" class="quick-chip" on:click=move |_| ctx.batch_target_view.set(vc.clone())>{v}</button> }
                                }).collect_view()}
                            </div>
                            <input type="text" placeholder="按任务名筛选列表..." prop:value=move || batch_filter.get() on:input=move |ev| batch_filter.set(event_target_value(&ev)) />
                            <div class="batch-jobs-list">
                                {move || {
                                    let q = batch_filter.get().trim().to_ascii_lowercase();
                                    ctx.jobs.get().into_iter().filter(|item| q.is_empty() || item.job.name.to_ascii_lowercase().contains(&q)).map(|item| {
                                        let jid = item.job.id;
                                        view! {
                                            <label class="batch-job-item">
                                                <input type="checkbox" class="chk-dark"
                                                    prop:checked=move || ctx.batch_selected.get().contains(&jid)
                                                    on:change=move |ev| ctx.batch_selected.update(|set| {
                                                        if event_target_checked(&ev) { set.insert(jid); } else { set.remove(&jid); }
                                                    })
                                                />
                                                <span class="batch-job-name">{item.job.name}</span>
                                                <span class="meta-chip">{item.job.view_name}</span>
                                            </label>
                                        }
                                    }).collect_view()
                                }}
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </Show>
    }
}

#[component]
fn HistoryDrawer(ctx: AppCtx) -> impl IntoView {
    view! {
        <Show when=move || ctx.history_open.get()>
            <div class="drawer-backdrop" on:click=move |ev| {
                if ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).map(|el| el.class_name().contains("drawer-backdrop")).unwrap_or(false) {
                    ctx.history_open.set(false);
                }
            }>
                <div class="drawer">
                    <div class="drawer-head">
                        <div>
                            <strong>{move || ctx.history_job.get().map(|j| format!("构建历史 · {}", j.name)).unwrap_or_default()}</strong>
                            <div class="muted xs">{move || ctx.history_job.get().map(|j| format!("{} · {}", j.view_name, j.git_branch)).unwrap_or_default()}</div>
                        </div>
                        <div class="spacer"></div>
                        <button class="btn primary sm" on:click=move |_| {
                            if let Some(j) = ctx.history_job.get_untracked() {
                                ctx.history_open.set(false);
                                ctx.trigger_direct(j);
                            }
                        }>"触发构建"</button>
                        <button type="button" class="icon-btn" on:click=move |_| ctx.history_open.set(false)>"✕"</button>
                    </div>
                    <div class="drawer-body flush">
                        <div class="history-list">
                            {move || {
                                let list = ctx.history_builds.get();
                                if list.is_empty() {
                                    return view! { <div class="log-empty">"暂无构建记录"</div> }.into_any();
                                }
                                list.into_iter().map(|b| {
                                    let bid = b.id;
                                    let jid = b.job_id;
                                    let jname = b.job_name.clone();
                                    let bnum = b.build_number;
                                    let st = b.status.as_str().to_string();
                                    view! {
                                        <div class="history-item" on:click=move |_| ctx.open_log(bid, Some(jid), jname.clone(), Some(bnum), st.clone())>
                                            <span class=format!("status-pill {}", b.status.as_str())>{status_label(b.status.as_str())}</span>
                                            <div class="history-main">
                                                <div class="history-title"><span class="mono">{format!("#{bnum}")}</span><span class="muted xs">{b.git_branch.unwrap_or_default()}</span></div>
                                                <div class="history-meta">{format!("{} ({}) · {} · {}", b.triggered_by, b.trigger_source, fmt_rel_time(&b.created_at.to_rfc3339()), fmt_duration(b.duration_ms))}</div>
                                            </div>
                                            <span class="muted xs">"查看日志 ›"</span>
                                        </div>
                                    }
                                }).collect_view().into_any()
                            }}
                        </div>
                    </div>
                </div>
            </div>
        </Show>
    }
}

#[component]
fn TriggerModal(ctx: AppCtx) -> impl IntoView {
    view! {
        <Show when=move || ctx.trigger_job.get().is_some()>
            <div class="modal">
                <form class="modal-panel sm" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let Some(job) = ctx.trigger_job.get_untracked() else { return; };
                    let branch = ctx.trigger_branch.get_untracked().trim().to_string();
                    let req = TriggerBuildRequest {
                        params: ctx.trigger_params.get_untracked(),
                        git_branch: if branch.is_empty() { None } else { Some(branch) },
                    };
                    let tok = ctx.token.get_untracked();
                    spawn_local(async move {
                        match send_json::<_, TriggerBuildResponse>("POST", &format!("/api/jobs/{}/build", job.id), &tok, &req).await {
                            Ok(resp) => {
                                ctx.trigger_job.set(None);
                                ctx.toast(format!("已触发 {} #{}", job.name, resp.build.build_number), "ok");
                                ctx.open_log(resp.build.id, Some(job.id), job.name, Some(resp.build.build_number), resp.build.status.as_str().to_string());
                                ctx.refresh_core();
                            }
                            Err(e) => ctx.toast(e, "err"),
                        }
                    });
                }>
                    <div class="modal-head">
                        <div><strong>{move || ctx.trigger_job.get().map(|j| format!("构建 · {}", j.name)).unwrap_or_default()}</strong><div class="muted xs">"可临时覆盖分支或调整参数"</div></div>
                        <div class="spacer"></div>
                        <button type="button" class="icon-btn" on:click=move |_| ctx.trigger_job.set(None)>"✕"</button>
                    </div>
                    <div class="modal-body">
                        <div class="field"><label>"Git 分支"</label><input prop:value=move || ctx.trigger_branch.get() on:input=move |ev| ctx.trigger_branch.set(event_target_value(&ev)) /></div>
                        <div class="params-inputs">
                            {move || ctx.trigger_job.get().map(|j| j.params.into_iter().map(|p| {
                                let pname = p.name.clone();
                                let pset = p.name.clone();
                                view! {
                                    <div class="field">
                                        <label>{p.name.clone()}</label>
                                        <input prop:value=move || ctx.trigger_params.get().get(&pname).cloned().unwrap_or_default() on:input=move |ev| ctx.trigger_params.update(|m| { m.insert(pset.clone(), event_target_value(&ev)); }) />
                                    </div>
                                }
                            }).collect_view())}
                        </div>
                    </div>
                    <div class="modal-foot">
                        <button type="button" class="btn ghost" on:click=move |_| ctx.trigger_job.set(None)>"取消"</button>
                        <button type="submit" class="btn primary">"立即开始构建"</button>
                    </div>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn LogModal(ctx: AppCtx) -> impl IntoView {
    view! {
        <Show when=move || ctx.log_open.get()>
            <div class="modal">
                <div class=move || if ctx.log_fullscreen.get() { "modal-panel log-panel fullscreen" } else { "modal-panel log-panel" }>
                    <div class="log-head">
                        <div class="log-head-left">
                            <span class=move || format!("status-pill {}", ctx.log_status.get())>{move || status_label(&ctx.log_status.get())}</span>
                            <strong class="log-title">
                                {move || format!("{}{}", ctx.log_job_name.get(), ctx.log_build_num.get().map(|n| format!(" #{n}")).unwrap_or_default())}
                            </strong>
                            <span class="muted xs mono">{move || ctx.log_meta.get()}</span>
                        </div>
                        <div class="log-head-actions">
                            <Show when=move || ctx.log_job_id.get().is_some()>
                                <button class="btn ghost sm" on:click=move |_| {
                                    if let Some(jid) = ctx.log_job_id.get_untracked()
                                        && let Some(item) = ctx.jobs.get_untracked().into_iter().find(|x| x.job.id == jid)
                                    {
                                        ctx.close_log();
                                        ctx.trigger_direct(item.job);
                                    }
                                }>"重新构建"</button>
                            </Show>
                            <Show when=move || matches!(ctx.log_status.get().as_str(), "running" | "queued")>
                                <button class="btn danger sm" on:click=move |_| {
                                    if let Some(bid) = ctx.log_build_id.get_untracked() {
                                        let tok = ctx.token.get_untracked();
                                        spawn_local(async move {
                                            match send_empty("POST", &format!("/api/builds/{bid}/cancel"), &tok, None).await {
                                                Ok(()) => ctx.toast("已发送取消请求", "ok"),
                                                Err(e) => ctx.toast(e, "err"),
                                            }
                                        });
                                    }
                                }>"取消构建"</button>
                            </Show>
                            <button class="icon-btn" title="全屏" on:click=move |_| ctx.log_fullscreen.update(|v| *v = !*v)>"⛶"</button>
                            <button class="icon-btn" title="关闭" on:click=move |_| ctx.close_log()>"✕"</button>
                        </div>
                    </div>
                    <div class="log-toolbar">
                        <div class="log-search">
                            <input placeholder="过滤日志关键词..." prop:value=move || ctx.log_search.get() on:input=move |ev| ctx.log_search.set(event_target_value(&ev)) />
                        </div>
                        <label class="chip-toggle"><input type="checkbox" prop:checked=move || ctx.log_only_errors.get() on:change=move |ev| ctx.log_only_errors.set(event_target_checked(&ev)) /><span>"仅看错误"</span></label>
                        <label class="chip-toggle"><input type="checkbox" prop:checked=move || ctx.log_autoscroll.get() on:change=move |ev| ctx.log_autoscroll.set(event_target_checked(&ev)) /><span>"自动滚动"</span></label>
                        <div class="spacer"></div>
                        <span class="muted xs mono">
                            {move || {
                                let all = ctx.log_lines.get();
                                let total = ctx.log_total_lines.get().max(all.len());
                                let q = ctx.log_search.get();
                                let ql = q.trim().to_ascii_lowercase();
                                let only_err = ctx.log_only_errors.get();
                                if ql.is_empty() && !only_err {
                                    if total > all.len() {
                                        format!("已加载 {} / {total} 行", all.len())
                                    } else {
                                        format!("{} 行", all.len())
                                    }
                                } else {
                                    let n = all.iter().filter(|l| {
                                        if !ql.is_empty() && !l.plain.to_ascii_lowercase().contains(&ql) { return false; }
                                        if only_err && l.level != "is-error" { return false; }
                                        true
                                    }).count();
                                    format!("显示 {n} / {} 行", all.len())
                                }
                            }}
                        </span>
                        <button class="btn ghost xs" on:click=move |_| {
                            let text = ctx.log_lines.get_untracked().into_iter().map(|l| l.plain).collect::<Vec<_>>().join("\n");
                            spawn_local(async move {
                                match copy_to_clipboard(&text).await {
                                    Ok(()) => ctx.toast("已复制当前加载的日志", "ok"),
                                    Err(e) => ctx.toast(e, "err"),
                                }
                            });
                        }>"复制"</button>
                        <button class="btn ghost xs" on:click=move |_| {
                            let name = format!("{}-{}.log", ctx.log_job_name.get_untracked(), ctx.log_build_num.get_untracked().unwrap_or(0));
                            if ctx.log_has_more.get_untracked()
                                && let Some(bid) = ctx.log_build_id.get_untracked()
                            {
                                let tok = ctx.token.get_untracked();
                                spawn_local(async move {
                                    match get_text(&format!("/api/builds/{bid}/log"), &tok).await {
                                        Ok(raw) => download_text_file(&name, &strip_ansi(&raw)),
                                        Err(e) => ctx.toast(format!("下载完整日志失败: {e}"), "err"),
                                    }
                                });
                            } else {
                                let text = ctx.log_lines.get_untracked().into_iter().map(|l| l.plain).collect::<Vec<_>>().join("\n");
                                download_text_file(&name, &text);
                            }
                        }>"下载 .log"</button>
                    </div>
                    <Show when=move || ctx.log_loading.get() || matches!(ctx.log_status.get().as_str(), "running" | "queued")>
                        <div class="fx-wave-bar" aria-hidden="true">
                            <SignalWave class=Signal::derive(|| "auth-wave verifying".to_string()) />
                        </div>
                    </Show>
                    <div id="log-output" class="terminal-wrap">
                        <Show when=move || ctx.log_has_more.get()>
                            <div class="log-more-bar">
                                <span class="muted xs mono">
                                    {move || format!("前面还有 {} 行未加载（当前自第 {} 行起）", ctx.log_start_line.get().saturating_sub(1), ctx.log_start_line.get())}
                                </span>
                                <div class="spacer"></div>
                                <button class="btn ghost xs" disabled=move || ctx.log_loading_more.get() on:click=move |_| ctx.load_older_log(false)>
                                    {move || if ctx.log_loading_more.get() { "加载中…" } else { "↑ 加载更早 500 行" }}
                                </button>
                                <button class="btn ghost xs" disabled=move || ctx.log_loading_more.get() on:click=move |_| ctx.load_older_log(true)>"加载全部"</button>
                            </div>
                        </Show>
                        {move || {
                            if ctx.log_loading.get() && ctx.log_lines.get().is_empty() {
                                return view! { <div class="log-empty">"正在加载日志…"</div> }.into_any();
                            }
                            let q = ctx.log_search.get();
                            let ql = q.trim().to_ascii_lowercase();
                            let only_err = ctx.log_only_errors.get();
                            let has_q = !ql.is_empty();
                            let matched: Vec<_> = ctx.log_lines.get().into_iter().filter(|l| {
                                if has_q && !l.plain.to_ascii_lowercase().contains(&ql) { return false; }
                                if only_err && l.level != "is-error" { return false; }
                                true
                            }).collect();
                            if matched.is_empty() {
                                return view! { <div class="log-empty">"暂无匹配日志输出"</div> }.into_any();
                            }
                            matched.into_iter().map(|l| {
                                let cls = format!("log-line {}", l.level);
                                let html = if has_q {
                                    ansi_to_html(&l.raw, &q)
                                } else {
                                    l.html
                                };
                                view! { <div class=cls><span class="log-ln">{l.n}</span><span class="log-txt" inner_html=html></span></div> }
                            }).collect_view().into_any()
                        }}
                    </div>
                </div>
            </div>
        </Show>
    }
}

#[component]
fn SshModal(ctx: AppCtx) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let host = RwSignal::new(String::new());
    let port = RwSignal::new("22".to_string());
    let username = RwSignal::new("root".to_string());
    let auth_type = RwSignal::new(SshAuthType::Password);
    let password = RwSignal::new(String::new());
    let private_key = RwSignal::new(String::new());
    let key_passphrase = RwSignal::new(String::new());
    let remote_dir = RwSignal::new(String::new());
    let verifying = RwSignal::new(false);
    let saving = RwSignal::new(false);
    let verify_result = RwSignal::new(Option::<VerifySshTargetResponse>::None);

    let build_req = move || -> Result<UpsertSshTargetRequest, String> {
        let nm = name.get_untracked().trim().to_string();
        let hs = host.get_untracked().trim().to_string();
        let pt: u16 = port
            .get_untracked()
            .trim()
            .parse()
            .ok()
            .filter(|p: &u16| *p >= 1)
            .ok_or_else(|| "端口必须是 1-65535 的整数".to_string())?;
        let usr = username.get_untracked().trim().to_string();
        let at = auth_type.get_untracked();
        if nm.is_empty() {
            return Err("请填写目标名称".into());
        }
        if hs.is_empty() {
            return Err("请填写主机地址".into());
        }
        if usr.is_empty() {
            return Err("请填写用户名".into());
        }
        let pw = password.get_untracked();
        let pk = private_key.get_untracked();
        let pp = key_passphrase.get_untracked();
        match at {
            SshAuthType::Password if pw.is_empty() => return Err("请输入 SSH 登录密码".into()),
            SshAuthType::PrivateKey if pk.trim().is_empty() => {
                return Err("请粘贴 SSH 私钥内容".into())
            }
            SshAuthType::PrivateKey if !pk.contains("PRIVATE KEY") => {
                return Err("私钥格式无效（需包含 BEGIN ... PRIVATE KEY 头）".into())
            }
            _ => {}
        }
        Ok(UpsertSshTargetRequest {
            name: nm,
            host: hs,
            port: pt,
            username: usr,
            auth_type: at,
            password: if at == SshAuthType::Password && !pw.is_empty() {
                Some(pw)
            } else {
                None
            },
            private_key: if at == SshAuthType::PrivateKey && !pk.trim().is_empty() {
                Some(pk)
            } else {
                None
            },
            key_passphrase: if at == SshAuthType::PrivateKey && !pp.is_empty() {
                Some(pp)
            } else {
                None
            },
            key_path: None,
            remote_dir: remote_dir.get_untracked().trim().to_string(),
        })
    };

    let reset_form = move || {
        name.set(String::new());
        host.set(String::new());
        port.set("22".to_string());
        username.set("root".to_string());
        auth_type.set(SshAuthType::Password);
        password.set(String::new());
        private_key.set(String::new());
        key_passphrase.set(String::new());
        remote_dir.set(String::new());
        verify_result.set(None);
    };

    let on_verify = move |_| {
        let req = match build_req() {
            Ok(r) => r,
            Err(e) => {
                verify_result.set(Some(VerifySshTargetResponse {
                    ok: false,
                    message: "参数校验失败".into(),
                    detail: Some(e),
                }));
                return;
            }
        };
        verifying.set(true);
        verify_result.set(None);
        let tok = ctx.token.get_untracked();
        spawn_local(async move {
            match send_json::<_, VerifySshTargetResponse>(
                "POST",
                "/api/admin/ssh-targets/verify",
                &tok,
                &req,
            )
            .await
            {
                Ok(res) => verify_result.set(Some(res)),
                Err(e) => verify_result.set(Some(VerifySshTargetResponse {
                    ok: false,
                    message: "校验请求失败".into(),
                    detail: Some(e),
                })),
            }
            verifying.set(false);
        });
    };

    view! {
        <Show when=move || ctx.ssh_modal_open.get()>
            <div class="modal">
                <form class="modal-panel" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let req = match build_req() {
                        Ok(r) => r,
                        Err(e) => {
                            verify_result.set(Some(VerifySshTargetResponse {
                                ok: false,
                                message: "参数校验失败".into(),
                                detail: Some(e),
                            }));
                            return;
                        }
                    };
                    saving.set(true);
                    let tok = ctx.token.get_untracked();
                    spawn_local(async move {
                        match send_json::<_, SshTarget>("POST", "/api/admin/ssh-targets", &tok, &req).await {
                            Ok(_) => {
                                reset_form();
                                ctx.ssh_modal_open.set(false);
                                ctx.toast("SSH 目标已加密保存", "ok");
                                ctx.load_ssh();
                            }
                            Err(e) => {
                                verify_result.set(Some(VerifySshTargetResponse {
                                    ok: false,
                                    message: "保存失败".into(),
                                    detail: Some(e.clone()),
                                }));
                                ctx.toast(e, "err");
                            }
                        }
                        saving.set(false);
                    });
                }>
                    <div class="modal-head">
                        <div>
                            <strong>"添加 SSH 目标"</strong>
                            <div class="muted xs">"凭据直接输入，后端使用 AES-256-GCM 加密存储"</div>
                        </div>
                        <div class="spacer"></div>
                        <button type="button" class="icon-btn" on:click=move |_| { reset_form(); ctx.ssh_modal_open.set(false); }>"✕"</button>
                    </div>
                    <div class="modal-body form-grid">
                        <div class="field full"><label>"名称 *"</label><input required placeholder="例如 prod-app-01" prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev)) /></div>
                        <div class="field"><label>"主机 *"</label><input required placeholder="域名或 IP" prop:value=move || host.get() on:input=move |ev| host.set(event_target_value(&ev)) /></div>
                        <div class="field"><label>"端口 *"</label><input type="number" min="1" max="65535" required prop:value=move || port.get() on:input=move |ev| port.set(event_target_value(&ev)) /></div>
                        <div class="field"><label>"用户名 *"</label><input required prop:value=move || username.get() on:input=move |ev| username.set(event_target_value(&ev)) /></div>
                        <div class="field">
                            <label>"认证方式 *"</label>
                            <div class="seg-group" style="width:100%">
                                <button
                                    type="button"
                                    class=move || if auth_type.get() == SshAuthType::Password { "seg-btn active" } else { "seg-btn" }
                                    style="flex:1;font-size:12.5px"
                                    on:click=move |_| { auth_type.set(SshAuthType::Password); verify_result.set(None); }
                                >"密码认证"</button>
                                <button
                                    type="button"
                                    class=move || if auth_type.get() == SshAuthType::PrivateKey { "seg-btn active" } else { "seg-btn" }
                                    style="flex:1;font-size:12.5px"
                                    on:click=move |_| { auth_type.set(SshAuthType::PrivateKey); verify_result.set(None); }
                                >"私钥认证"</button>
                            </div>
                        </div>
                        <Show when=move || auth_type.get() == SshAuthType::Password>
                            <div class="field full">
                                <label>"SSH 密码 *（加密保存，保存后不再回显）"</label>
                                <input
                                    type="password"
                                    autocomplete="new-password"
                                    placeholder="直接输入远程主机登录密码"
                                    prop:value=move || password.get()
                                    on:input=move |ev| password.set(event_target_value(&ev))
                                />
                            </div>
                        </Show>
                        <Show when=move || auth_type.get() == SshAuthType::PrivateKey>
                            <div class="field full">
                                <label>"SSH 私钥内容 *（加密保存，保存后不再回显）"</label>
                                <textarea
                                    class="code-input"
                                    rows="6"
                                    placeholder="-----BEGIN OPENSSH PRIVATE KEY-----\n...\n-----END OPENSSH PRIVATE KEY-----"
                                    prop:value=move || private_key.get()
                                    on:input=move |ev| private_key.set(event_target_value(&ev))
                                ></textarea>
                            </div>
                            <div class="field full">
                                <label>"私钥口令（可选，若私钥已设置 passphrase）"</label>
                                <input
                                    type="password"
                                    autocomplete="new-password"
                                    placeholder="无口令可留空"
                                    prop:value=move || key_passphrase.get()
                                    on:input=move |ev| key_passphrase.set(event_target_value(&ev))
                                />
                            </div>
                        </Show>
                        <div class="field full"><label>"远程目录"</label><input placeholder="/data/app" prop:value=move || remote_dir.get() on:input=move |ev| remote_dir.set(event_target_value(&ev)) /></div>
                        {move || verify_result.get().map(|res| {
                            let cls = if res.ok { "cred-verify ok full" } else { "cred-verify err full" };
                            view! {
                                <div class=cls style="margin-top:0">
                                    <span class="cred-verify-badge">{res.message}</span>
                                    {res.detail.map(|d| view! { <span class="mono xs">{d}</span> })}
                                </div>
                            }
                        })}
                    </div>
                    <div class="modal-foot">
                        <button type="button" class="btn ghost" disabled=move || verifying.get() on:click=on_verify>
                            {move || if verifying.get() { "校验中..." } else { "校验连接" }}
                        </button>
                        <div class="spacer"></div>
                        <button type="button" class="btn ghost" on:click=move |_| { reset_form(); ctx.ssh_modal_open.set(false); }>"取消"</button>
                        <button type="submit" class="btn primary" disabled=move || saving.get()>
                            {move || if saving.get() { "加密保存中..." } else { "加密保存" }}
                        </button>
                    </div>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn UserModal(ctx: AppCtx) -> impl IntoView {
    let username = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let role = RwSignal::new("user".to_string());
    let access_roles = RwSignal::new(String::new());
    let enabled = RwSignal::new(true);

    Effect::new(move |_| {
        if ctx.user_modal_open.get() {
            if let Some(u) = ctx.editing_user.get_untracked() {
                username.set(u.username);
                password.set(String::new());
                role.set(u.role.as_str().to_string());
                access_roles.set(u.access_roles.join(", "));
                enabled.set(!u.disabled);
            } else {
                username.set(String::new());
                password.set(String::new());
                role.set("user".to_string());
                access_roles.set(String::new());
                enabled.set(true);
            }
        }
    });

    view! {
        <Show when=move || ctx.user_modal_open.get()>
            <div class="modal">
                <form class="modal-panel sm" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let groups: Vec<String> = access_roles.get_untracked().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    let pw = password.get_untracked();
                    let r = UserRole::parse(&role.get_untracked());
                    let tok = ctx.token.get_untracked();
                    let edit = ctx.editing_user.get_untracked();
                    spawn_local(async move {
                        let res: Result<User, String> = if let Some(u) = edit {
                            let req = UpdateUserRequest {
                                role: Some(r),
                                access_roles: Some(groups),
                                disabled: Some(!enabled.get_untracked()),
                                password: Some(pw).filter(|s| !s.is_empty()),
                            };
                            send_json("PUT", &format!("/api/admin/users/{}", u.id), &tok, &req).await
                        } else {
                            let req = CreateUserRequest {
                                username: username.get_untracked().trim().to_string(),
                                password: pw,
                                role: r,
                                access_roles: groups,
                            };
                            send_json("POST", "/api/admin/users", &tok, &req).await
                        };
                        match res {
                            Ok(_) => { ctx.user_modal_open.set(false); ctx.toast("用户已保存", "ok"); ctx.load_users_and_roles(); }
                            Err(e) => ctx.toast(e, "err"),
                        }
                    });
                }>
                    <div class="modal-head"><strong>{move || if ctx.editing_user.get().is_some() { "编辑用户" } else { "新建用户" }}</strong><div class="spacer"></div><button type="button" class="icon-btn" on:click=move |_| ctx.user_modal_open.set(false)>"✕"</button></div>
                    <div class="modal-body form-grid">
                        <div class="field full"><label>"用户名 *"</label><input required disabled=move || ctx.editing_user.get().is_some() prop:value=move || username.get() on:input=move |ev| username.set(event_target_value(&ev)) /></div>
                        <div class="field full"><label>{move || if ctx.editing_user.get().is_some() { "重置密码（留空不修改）" } else { "密码 *" }}</label><input type="password" required=move || ctx.editing_user.get().is_none() prop:value=move || password.get() on:input=move |ev| password.set(event_target_value(&ev)) /></div>
                        <div class="field"><label>"系统角色"</label><select prop:value=move || role.get() on:change=move |ev| role.set(event_target_value(&ev))><option value="user">"普通用户"</option><option value="admin">"管理员"</option></select></div>
                        <div class="field"><label>"状态"</label><label class="switch-row compact"><input type="checkbox" prop:checked=move || enabled.get() on:change=move |ev| enabled.set(event_target_checked(&ev)) /><span>"账号启用"</span></label></div>
                        <div class="field full">
                            <label>"RBAC 权限组（逗号分隔，可点击下方角色快速追加）"</label>
                            <input prop:value=move || access_roles.get() on:input=move |ev| access_roles.set(event_target_value(&ev)) />
                            <div class="quick-chips">
                                {move || ctx.roles.get().into_iter().map(|r| {
                                    let rname = r.name.clone();
                                    view! {
                                        <button type="button" class="quick-chip" on:click=move |_| {
                                            let cur = access_roles.get_untracked();
                                            let mut items: Vec<String> = cur.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                                            if !items.iter().any(|x| x == &rname) {
                                                items.push(rname.clone());
                                                access_roles.set(items.join(", "));
                                            }
                                        }>{r.name}</button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>
                    </div>
                    <div class="modal-foot"><button type="button" class="btn ghost" on:click=move |_| ctx.user_modal_open.set(false)>"取消"</button><button type="submit" class="btn primary">"保存"</button></div>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn RoleModal(ctx: AppCtx) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let pattern = RwSignal::new(".*".to_string());
    let can_build = RwSignal::new(true);
    let can_cancel = RwSignal::new(true);
    let can_edit = RwSignal::new(false);

    Effect::new(move |_| {
        if ctx.role_modal_open.get() {
            if let Some(r) = ctx.editing_role.get_untracked() {
                name.set(r.name);
                pattern.set(r.job_pattern);
                can_build.set(r.can_build);
                can_cancel.set(r.can_cancel);
                can_edit.set(r.can_edit);
            } else {
                name.set(String::new());
                pattern.set(".*".to_string());
                can_build.set(true);
                can_cancel.set(true);
                can_edit.set(false);
            }
        }
    });

    view! {
        <Show when=move || ctx.role_modal_open.get()>
            <div class="modal">
                <form class="modal-panel sm" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let role = RbacRole {
                        name: name.get_untracked().trim().to_string(),
                        job_pattern: pattern.get_untracked().trim().to_string(),
                        can_build: can_build.get_untracked(),
                        can_cancel: can_cancel.get_untracked(),
                        can_edit: can_edit.get_untracked(),
                    };
                    let tok = ctx.token.get_untracked();
                    spawn_local(async move {
                        let raw = serde_json::to_string(&role).unwrap_or_default();
                        match send_empty("PUT", "/api/admin/roles", &tok, Some(raw)).await {
                            Ok(()) => { ctx.role_modal_open.set(false); ctx.toast("RBAC 角色已保存", "ok"); ctx.load_users_and_roles(); }
                            Err(e) => ctx.toast(e, "err"),
                        }
                    });
                }>
                    <div class="modal-head"><strong>"新增 / 更新 RBAC 角色"</strong><div class="spacer"></div><button type="button" class="icon-btn" on:click=move |_| ctx.role_modal_open.set(false)>"✕"</button></div>
                    <div class="modal-body form-grid">
                        <div class="field full"><label>"角色名 *"</label><input required prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev)) /></div>
                        <div class="field full"><label>"任务匹配正则 *"</label><input required prop:value=move || pattern.get() on:input=move |ev| pattern.set(event_target_value(&ev)) /></div>
                        <div class="field full muted xs">{move || match count_pattern_matches(&pattern.get(), &ctx.jobs.get()) { Ok(n) => format!("当前正则匹配 {n} / {} 个任务", ctx.jobs.get().len()), Err(e) => e.to_string() }}</div>
                        <div class="field full checks-row">
                            <label class="switch-row compact"><input type="checkbox" prop:checked=move || can_build.get() on:change=move |ev| can_build.set(event_target_checked(&ev)) /><span>"允许构建"</span></label>
                            <label class="switch-row compact"><input type="checkbox" prop:checked=move || can_cancel.get() on:change=move |ev| can_cancel.set(event_target_checked(&ev)) /><span>"允许取消"</span></label>
                            <label class="switch-row compact"><input type="checkbox" prop:checked=move || can_edit.get() on:change=move |ev| can_edit.set(event_target_checked(&ev)) /><span>"允许编辑"</span></label>
                        </div>
                    </div>
                    <div class="modal-foot"><button type="button" class="btn ghost" on:click=move |_| ctx.role_modal_open.set(false)>"取消"</button><button type="submit" class="btn primary">"保存角色"</button></div>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn NotifyModal(ctx: AppCtx) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let kind = RwSignal::new("wechat".to_string());
    let url = RwSignal::new(String::new());
    let enabled = RwSignal::new(true);
    let is_default = RwSignal::new(false);

    Effect::new(move |_| {
        if ctx.notify_modal_open.get() {
            if let Some(c) = ctx.editing_channel.get_untracked() {
                name.set(c.name);
                kind.set(c.kind.as_str().to_string());
                url.set(c.webhook_url);
                enabled.set(c.enabled);
                is_default.set(c.is_default);
            } else {
                name.set(String::new());
                kind.set("wechat".to_string());
                url.set(String::new());
                enabled.set(true);
                is_default.set(false);
            }
        }
    });

    view! {
        <Show when=move || ctx.notify_modal_open.get()>
            <div class="modal">
                <form class="modal-panel sm" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let req = UpsertNotifyChannelRequest {
                        name: name.get_untracked().trim().to_string(),
                        kind: NotifyChannelKind::parse(&kind.get_untracked()),
                        webhook_url: url.get_untracked().trim().to_string(),
                        enabled: enabled.get_untracked(),
                        is_default: is_default.get_untracked(),
                    };
                    let tok = ctx.token.get_untracked();
                    let edit = ctx.editing_channel.get_untracked();
                    spawn_local(async move {
                        let res: Result<NotifyChannel, String> = if let Some(c) = edit {
                            send_json("PUT", &format!("/api/admin/notify-channels/{}", c.id), &tok, &req).await
                        } else {
                            send_json("POST", "/api/admin/notify-channels", &tok, &req).await
                        };
                        match res {
                            Ok(_) => { ctx.notify_modal_open.set(false); ctx.toast("通知渠道已保存", "ok"); ctx.load_settings(); }
                            Err(e) => ctx.toast(e, "err"),
                        }
                    });
                }>
                    <div class="modal-head"><strong>{move || if ctx.editing_channel.get().is_some() { "编辑通知渠道" } else { "添加通知渠道" }}</strong><div class="spacer"></div><button type="button" class="icon-btn" on:click=move |_| ctx.notify_modal_open.set(false)>"✕"</button></div>
                    <div class="modal-body form-grid">
                        <div class="field full"><label>"渠道名称 *"</label><input required prop:value=move || name.get() on:input=move |ev| name.set(event_target_value(&ev)) /></div>
                        <div class="field"><label>"类型"</label><select prop:value=move || kind.get() on:change=move |ev| kind.set(event_target_value(&ev))><option value="wechat">"企业微信 (Markdown)"</option><option value="webhook">"通用 Webhook (JSON POST)"</option></select></div>
                        <div class="field"><label>"选项"</label><div class="checks-row" style="padding-top:6px"><label class="switch-row compact"><input type="checkbox" prop:checked=move || enabled.get() on:change=move |ev| enabled.set(event_target_checked(&ev)) /><span>"启用"</span></label><label class="switch-row compact"><input type="checkbox" prop:checked=move || is_default.get() on:change=move |ev| is_default.set(event_target_checked(&ev)) /><span>"默认"</span></label></div></div>
                        <div class="field full"><label>"Webhook URL *"</label><input required prop:value=move || url.get() on:input=move |ev| url.set(event_target_value(&ev)) /></div>
                    </div>
                    <div class="modal-foot"><button type="button" class="btn ghost" on:click=move |_| ctx.notify_modal_open.set(false)>"取消"</button><button type="submit" class="btn primary">"保存渠道"</button></div>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn PasswordModal(ctx: AppCtx) -> impl IntoView {
    let old_pw = RwSignal::new(String::new());
    let new_pw = RwSignal::new(String::new());
    view! {
        <Show when=move || ctx.pw_modal_open.get()>
            <div class="modal">
                <form class="modal-panel xs" on:submit=move |ev: leptos::ev::SubmitEvent| {
                    ev.prevent_default();
                    let req = ChangePasswordRequest {
                        current_password: old_pw.get_untracked(),
                        new_password: new_pw.get_untracked(),
                    };
                    let tok = ctx.token.get_untracked();
                    spawn_local(async move {
                        let raw = serde_json::to_string(&req).unwrap_or_default();
                        match send_empty("POST", "/api/auth/password", &tok, Some(raw)).await {
                            Ok(()) => { ctx.pw_modal_open.set(false); old_pw.set(String::new()); new_pw.set(String::new()); ctx.toast("密码已更新", "ok"); }
                            Err(e) => ctx.toast(e, "err"),
                        }
                    });
                }>
                    <div class="modal-head"><strong>"修改密码"</strong><div class="spacer"></div><button type="button" class="icon-btn" on:click=move |_| ctx.pw_modal_open.set(false)>"✕"</button></div>
                    <div class="modal-body">
                        <div class="field"><label>"当前密码"</label><input type="password" required prop:value=move || old_pw.get() on:input=move |ev| old_pw.set(event_target_value(&ev)) /></div>
                        <div class="field"><label>"新密码（至少 6 位）"</label><input type="password" required prop:value=move || new_pw.get() on:input=move |ev| new_pw.set(event_target_value(&ev)) /></div>
                    </div>
                    <div class="modal-foot"><button type="button" class="btn ghost" on:click=move |_| ctx.pw_modal_open.set(false)>"取消"</button><button type="submit" class="btn primary">"确认修改"</button></div>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn ConfirmModal(ctx: AppCtx) -> impl IntoView {
    view! {
        <Show when=move || ctx.confirm_state.get().is_some()>
            <div class="modal">
                <div class="modal-panel xs">
                    <div class="modal-head">
                        <strong>{move || ctx.confirm_state.get().map(|c| c.title).unwrap_or_default()}</strong>
                        <div class="spacer"></div>
                        <button type="button" class="icon-btn" on:click=move |_| ctx.resolve_confirm(false)>"✕"</button>
                    </div>
                    <div class="modal-body">
                        <p class="muted" style="margin:0;line-height:1.6">{move || ctx.confirm_state.get().map(|c| c.msg).unwrap_or_default()}</p>
                    </div>
                    <div class="modal-foot">
                        <button type="button" class="btn ghost" on:click=move |_| ctx.resolve_confirm(false)>"取消"</button>
                        <button
                            type="button"
                            class=move || if ctx.confirm_state.get().map(|c| c.danger).unwrap_or(true) { "btn danger" } else { "btn primary" }
                            on:click=move |_| ctx.resolve_confirm(true)
                        >{move || ctx.confirm_state.get().map(|c| c.confirm_label).unwrap_or_else(|| "确认".to_string())}</button>
                    </div>
                </div>
            </div>
        </Show>
    }
}
