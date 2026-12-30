//! WeChat Work Markdown webhook notifier (replaces Jenkins `wechat_work_notifier.groovy`).

use ci_common::{Build, BuildStatus, Job, WeChatConfig};
use serde_json::json;

pub async fn send_build_notification(
    client: &reqwest::Client,
    cfg: &WeChatConfig,
    job: &Job,
    build: &Build,
) {
    // Honor job-level and parameter-level `WX_NOTIFY` overrides (matching `1.39`).
    let param_enabled = build
        .params
        .get("WX_NOTIFY")
        .map(|v| {
            let s = v.trim().to_ascii_lowercase();
            !matches!(s.as_str(), "false" | "0" | "no" | "off" | "n")
        })
        .unwrap_or(true);

    if !job.wx_notify || !param_enabled {
        return;
    }

    let raw_hook = build
        .params
        .get("WX_WEBHOOK")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .or_else(|| job.wx_webhook.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()))
        .or_else(|| {
            if cfg.enabled && !cfg.default_webhook.trim().is_empty() {
                Some(cfg.default_webhook.trim())
            } else {
                None
            }
        });

    let Some(hook) = raw_hook else {
        return;
    };

    let url = if hook.starts_with("http://") || hook.starts_with("https://") {
        hook.to_string()
    } else {
        format!("https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key={hook}")
    };

    let (status_color, status_label) = match build.status {
        BuildStatus::Success => ("info", "构建成功"),
        BuildStatus::Aborted => ("comment", "已取消"),
        _ => ("warning", "构建失败"),
    };

    let duration = format_duration_ms(build.duration_ms.unwrap_or(0));
    let branch = build.git_branch.as_deref().unwrap_or("-");
    let commit = build.git_commit.as_deref().unwrap_or("-");
    let message = build.git_message.as_deref().unwrap_or("-");
    let base = cfg.public_base_url.trim_end_matches('/');

    let content = format!(
        "### <font color=\"{status_color}\">{status_label}</font> · {job_name} #{num}\n\
         > **分支**：{branch} (`{commit}`)\n\
         > **提交**：{message}\n\
         > **耗时**：{duration}\n\
         > **触发人**：{user}\n\
         > [查看日志]({base}/?build={build_id})",
        job_name = job.name,
        num = build.build_number,
        user = build.triggered_by,
        build_id = build.id,
    );

    let payload = json!({
        "msgtype": "markdown",
        "markdown": { "content": content }
    });

    match client
        .post(&url)
        .json(&payload)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
    {
        Ok(resp) if !resp.status().is_success() => {
            tracing::warn!(status = %resp.status(), job = %job.name, "wechat notify returned non-2xx");
        }
        Err(e) => {
            tracing::warn!(error = %e, job = %job.name, "wechat notify failed");
        }
        _ => {}
    }
}

fn format_duration_ms(ms: i64) -> String {
    if ms <= 0 {
        return "0秒".to_string();
    }
    let sec = ms / 1000;
    let min = sec / 60;
    if min > 0 {
        format!("{min}分{}秒", sec % 60)
    } else {
        format!("{sec}秒")
    }
}
