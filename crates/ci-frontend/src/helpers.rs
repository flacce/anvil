use ci_common::{BuildStatus, JobKind, JobSummary, UpsertJobRequest};
use regex::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LintLevel {
    Warn,
    Danger,
}

#[derive(Clone, Debug)]
pub struct ShellLint {
    pub level: LintLevel,
    pub msg: &'static str,
}

pub const SCRIPT_TEMPLATES: &[(&str, &str)] = &[
    (
        "基础拉取",
        "set -euo pipefail\necho \"[anvil] workspace: $WORKSPACE\"\nls -la\n",
    ),
    (
        "Maven 打包",
        "set -euo pipefail\nmvn -B -DskipTests clean package\nls -lh target/*.jar\n",
    ),
    (
        "前端构建",
        "set -euo pipefail\npnpm install --frozen-lockfile\npnpm run build\nls -la dist\n",
    ),
    (
        "SSH 发布",
        "set -euo pipefail\n# Upload built artifact to target host\nscp -r dist/* \"$DEPLOY_HOST:/data/app/\"\n",
    ),
];

/// Lightweight zero-dependency static checks for risky shell snippets.
pub fn lint_shell_script(script: &str) -> Vec<ShellLint> {
    let mut items = Vec::new();
    let lower = script.to_ascii_lowercase();
    if lower.contains("rm -rf / ")
        || lower.ends_with("rm -rf /")
        || lower.contains("rm -rf /*")
        || lower.contains("rm -rf --no-preserve-root")
    {
        items.push(ShellLint {
            level: LintLevel::Danger,
            msg: "检测到高危根目录删除 (rm -rf /)",
        });
    }
    if lower.contains("mkfs.") || lower.contains("dd if=") {
        items.push(ShellLint {
            level: LintLevel::Danger,
            msg: "检测到磁盘级写操作 (mkfs / dd)",
        });
    }
    if (lower.contains("curl ") || lower.contains("wget "))
        && (lower.contains("| sh") || lower.contains("| bash") || lower.contains("|sh"))
    {
        items.push(ShellLint {
            level: LintLevel::Warn,
            msg: "管道直接执行远程脚本 (curl/wget | sh)",
        });
    }
    if lower.contains("chmod 777") || lower.contains("chmod -r 777") {
        items.push(ShellLint {
            level: LintLevel::Warn,
            msg: "存在过宽权限设置 (chmod 777)",
        });
    }
    if lower.contains("password=") || lower.contains("api_key=") || lower.contains("access_token=") {
        items.push(ShellLint {
            level: LintLevel::Warn,
            msg: "疑似硬编码凭据字段，建议使用环境变量或凭据管理",
        });
    }
    items
}

pub fn short_repo_label(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return "无仓库".to_string();
    }
    trimmed
        .rsplit('/')
        .next()
        .map(|s| s.trim_end_matches(".git").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trimmed.to_string())
}

/// Computes changed field labels between the snapshot JSON and current request.
pub fn diff_job_requests(orig_json: &str, cur: &UpsertJobRequest) -> Vec<&'static str> {
    if orig_json.trim().is_empty() {
        return Vec::new();
    }
    let Ok(orig) = serde_json::from_str::<UpsertJobRequest>(orig_json) else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    if orig.name != cur.name {
        changed.push("名称");
    }
    if orig.view_name != cur.view_name {
        changed.push("视图");
    }
    if orig.description != cur.description {
        changed.push("描述");
    }
    if orig.kind != cur.kind {
        changed.push("类型");
    }
    if orig.enabled != cur.enabled {
        changed.push("启用状态");
    }
    if orig.git_url != cur.git_url {
        changed.push("仓库");
    }
    if orig.git_branch != cur.git_branch {
        changed.push("分支");
    }
    if orig.maven_args != cur.maven_args {
        changed.push("Maven 参数");
    }
    if orig.shell_script != cur.shell_script {
        changed.push("脚本");
    }
    if orig.ssh_target_id != cur.ssh_target_id {
        changed.push("SSH 目标");
    }
    if serde_json::to_string(&orig.params).ok() != serde_json::to_string(&cur.params).ok() {
        changed.push("构建参数");
    }
    if orig.days_to_keep != cur.days_to_keep
        || orig.num_to_keep != cur.num_to_keep
        || orig.timeout_secs != cur.timeout_secs
    {
        changed.push("保留/超时");
    }
    if orig.wx_notify != cur.wx_notify
        || orig.wx_webhook != cur.wx_webhook
        || orig.notify_channel_ids != cur.notify_channel_ids
    {
        changed.push("通知");
    }
    changed
}

pub fn fmt_duration(ms: Option<i64>) -> String {
    let Some(ms) = ms else {
        return "—".to_string();
    };
    let sec = ms as f64 / 1000.0;
    if sec < 60.0 {
        format!("{sec:.1}s")
    } else {
        let m = (sec / 60.0).floor() as i64;
        let s = (sec % 60.0).round() as i64;
        format!("{m}m {s}s")
    }
}

pub fn fmt_uptime(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}d {}h", secs / 86_400, (secs % 86_400) / 3600)
    }
}

pub fn fmt_rel_time(iso: &str) -> String {
    let Ok(dt) = chrono::DateTime::parse_from_rfc3339(iso) else {
        return "—".to_string();
    };
    let now_ms = js_sys::Date::now();
    let diff = ((now_ms - dt.timestamp_millis() as f64) / 1000.0).max(0.0);
    if diff < 60.0 {
        "刚刚".to_string()
    } else if diff < 3600.0 {
        format!("{} 分钟前", (diff / 60.0).floor() as i64)
    } else if diff < 86_400.0 {
        format!("{} 小时前", (diff / 3600.0).floor() as i64)
    } else {
        format!("{} 天前", (diff / 86_400.0).floor() as i64)
    }
}

pub fn status_label(st: &str) -> &'static str {
    match st {
        "success" => "成功",
        "failed" => "失败",
        "running" => "构建中",
        "queued" => "队列中",
        "aborted" => "已取消",
        "idle" => "未构建",
        "disabled" => "已禁用",
        _ => "未知",
    }
}

pub fn build_status_str(st: BuildStatus) -> &'static str {
    st.as_str()
}

pub fn job_kind_str(k: JobKind) -> &'static str {
    k.as_str()
}

pub fn job_effective_status(item: &JobSummary) -> &'static str {
    if !item.job.enabled {
        "disabled"
    } else if item.active_build_id.is_some() {
        "running"
    } else if let Some(ref b) = item.last_build {
        b.status.as_str()
    } else {
        "idle"
    }
}

pub fn count_pattern_matches(pattern: &str, jobs: &[JobSummary]) -> Result<usize, &'static str> {
    let p = pattern.trim();
    if p.is_empty() {
        return Ok(0);
    }
    if p == "*" || p == ".*" {
        return Ok(jobs.len());
    }
    let re = Regex::new(p).map_err(|_| "无效正则")?;
    Ok(jobs.iter().filter(|x| re.is_match(&x.job.name)).count())
}

pub fn unique_views(jobs: &[JobSummary]) -> Vec<String> {
    let mut views = Vec::new();
    for item in jobs {
        for v in ci_common::parse_job_views(&item.job.view_name) {
            if !views.iter().any(|x: &String| x == &v) {
                views.push(v);
            }
        }
    }
    views
}
