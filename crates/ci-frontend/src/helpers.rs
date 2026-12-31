use ci_common::{BuildStatus, JobKind, JobSummary};
use regex::Regex;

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
