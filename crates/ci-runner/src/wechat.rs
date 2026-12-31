//! Multi-channel webhook notifier supporting WeChat Work Markdown and generic JSON webhooks.

use ci_common::{
    AppError, AppResult, Build, BuildStatus, Job, NotifyChannel, NotifyChannelKind, WeChatConfig,
};
use serde_json::json;

pub async fn send_build_notification(
    client: &reqwest::Client,
    cfg: &WeChatConfig,
    channels: &[NotifyChannel],
    job: &Job,
    build: &Build,
) {
    // Honor job-level and parameter-level `WX_NOTIFY` overrides.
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

    let targets = resolve_targets(cfg, channels, job, build);
    if targets.is_empty() {
        return;
    }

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
    let link = format!("{base}/?build={}", build.id);

    let md_content = format!(
        "### <font color=\"{status_color}\">{status_label}</font> · {job_name} #{num}\n\
         > **分支**：{branch} (`{commit}`)\n\
         > **提交**：{message}\n\
         > **耗时**：{duration}\n\
         > **触发人**：{user}\n\
         > [查看日志]({link})",
        job_name = job.name,
        num = build.build_number,
        user = build.triggered_by,
    );

    for (kind, raw_url) in targets {
        let url = normalize_webhook_url(kind, &raw_url);
        let payload = match kind {
            NotifyChannelKind::Wechat => json!({
                "msgtype": "markdown",
                "markdown": { "content": md_content }
            }),
            NotifyChannelKind::Webhook => json!({
                "event": "build_finished",
                "job_name": job.name,
                "build_id": build.id,
                "build_number": build.build_number,
                "status": build.status.as_str(),
                "status_label": status_label,
                "branch": branch,
                "commit": commit,
                "message": message,
                "duration_ms": build.duration_ms.unwrap_or(0),
                "triggered_by": build.triggered_by,
                "log_url": link,
            }),
        };

        match client
            .post(&url)
            .json(&payload)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
        {
            Ok(resp) if !resp.status().is_success() => {
                tracing::warn!(status = %resp.status(), job = %job.name, kind = kind.as_str(), "notify returned non-2xx");
            }
            Err(e) => {
                tracing::warn!(error = %e, job = %job.name, kind = kind.as_str(), "notify failed");
            }
            _ => {}
        }
    }
}

pub async fn send_test_notification(
    client: &reqwest::Client,
    channel: &NotifyChannel,
    public_base_url: &str,
) -> AppResult<()> {
    let url = normalize_webhook_url(channel.kind, &channel.webhook_url);
    let base = public_base_url.trim_end_matches('/');
    let payload = match channel.kind {
        NotifyChannelKind::Wechat => json!({
            "msgtype": "markdown",
            "markdown": {
                "content": format!(
                    "### <font color=\"info\">Anvil 通知测试</font>\n> 渠道：**{}**\n> 状态：连通性正常\n> [打开控制台]({base}/)",
                    channel.name
                )
            }
        }),
        NotifyChannelKind::Webhook => json!({
            "event": "test",
            "channel": channel.name,
            "message": "Anvil notification channel connectivity test",
            "console_url": format!("{base}/"),
        }),
    };

    let resp = client
        .post(&url)
        .json(&payload)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("发送测试通知失败: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::BadRequest(format!(
            "远端返回 HTTP {}",
            resp.status()
        )));
    }
    Ok(())
}

fn resolve_targets(
    cfg: &WeChatConfig,
    channels: &[NotifyChannel],
    job: &Job,
    build: &Build,
) -> Vec<(NotifyChannelKind, String)> {
    // 1. Build-parameter override (`WX_WEBHOOK`) takes highest priority.
    if let Some(param_hook) = build
        .params
        .get("WX_WEBHOOK")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return vec![(NotifyChannelKind::Wechat, param_hook.to_string())];
    }

    // 2. Explicit per-job selected notification channels.
    if !job.notify_channel_ids.is_empty() {
        let selected: Vec<_> = channels
            .iter()
            .filter(|c| c.enabled && job.notify_channel_ids.contains(&c.id))
            .map(|c| (c.kind, c.webhook_url.clone()))
            .collect();
        if !selected.is_empty() {
            return selected;
        }
    }

    // 3. Legacy per-job custom WeChat webhook URL.
    if let Some(job_hook) = job
        .wx_webhook
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return vec![(NotifyChannelKind::Wechat, job_hook.to_string())];
    }

    // 4. Default enabled channels.
    let defaults: Vec<_> = channels
        .iter()
        .filter(|c| c.enabled && c.is_default)
        .map(|c| (c.kind, c.webhook_url.clone()))
        .collect();
    if !defaults.is_empty() {
        return defaults;
    }

    // 5. Fallback to legacy single default WeChat config.
    if cfg.enabled && !cfg.default_webhook.trim().is_empty() {
        return vec![(
            NotifyChannelKind::Wechat,
            cfg.default_webhook.trim().to_string(),
        )];
    }

    Vec::new()
}

fn normalize_webhook_url(kind: NotifyChannelKind, hook: &str) -> String {
    let trimmed = hook.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if matches!(kind, NotifyChannelKind::Wechat) {
        format!("https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key={trimmed}")
    } else {
        trimmed.to_string()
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
