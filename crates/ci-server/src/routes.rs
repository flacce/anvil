use std::collections::BTreeMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use axum::extract::{ConnectInfo, Path as AxumPath, Query, State, ws::WebSocketUpgrade};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use ci_common::{
    APP_NAME, APP_VERSION, AppError, AuthResponse, BatchViewRequest, ChangePasswordRequest,
    CreateUserRequest, GitAuthStatus, GitAuthVerifyRequest, GitAuthVerifyResponse,
    GitLabWebhookPayload, HealthResponse, ImportJenkinsRequest,
    JobSummary, LogEvent, LoginRequest, RbacRole, RenameViewRequest, TriggerBuildRequest,
    TriggerBuildResponse, UpdateGitAuthRequest, UpdateUserRequest, UpsertJobRequest,
    UpsertNotifyChannelRequest, UpsertSshTargetRequest, VerifySshTargetResponse, WeChatConfig,
    extract_git_https_host, git_auth_matches_host, normalize_git_host,
};
use ci_runner::{import_jenkins_home, send_test_notification};
use ci_storage::{hash_password, verify_password};
use futures_util::StreamExt;
use http::{HeaderMap, StatusCode, Uri};
use serde::Deserialize;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::auth_mw::{AuthUser, require_admin};
use crate::state::{ApiError, ApiResult, AppState};

pub fn build_router(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/auth/login", post(login))
        .route("/auth/password", post(change_password))
        .route("/jobs", get(list_jobs).post(create_job))
        .route("/jobs/{id}", get(get_job).put(update_job).delete(delete_job))
        .route("/jobs/{id}/build", post(trigger_build))
        .route("/jobs/{id}/builds", get(list_job_builds))
        .route("/builds", get(list_recent_builds))
        .route("/builds/{id}", get(get_build))
        .route("/builds/{id}/cancel", post(cancel_build))
        .route("/builds/{id}/log", get(get_build_log))
        .route("/builds/{id}/events", get(build_log_sse))
        .route("/builds/{id}/ws", get(build_log_ws))
        .route("/webhooks/gitlab", post(gitlab_webhook))
        .route("/admin/users", get(list_users).post(create_user))
        .route("/admin/users/{id}", put(update_user).delete(delete_user))
        .route("/admin/roles", get(list_roles).put(upsert_role))
        .route("/admin/ssh-targets", get(list_ssh_targets).post(create_ssh_target))
        .route("/admin/ssh-targets/verify", post(verify_ssh_target_draft))
        .route("/admin/ssh-targets/{id}/verify", post(verify_ssh_target_saved))
        .route("/admin/ssh-targets/{id}", delete(delete_ssh_target))
        .route("/admin/wechat", get(get_wechat).put(set_wechat))
        .route("/git-auth/summary", get(get_git_auth_summary))
        .route("/admin/git-auth", get(get_git_auth).put(set_git_auth))
        .route("/admin/git-auth/verify", post(verify_git_auth))
        .route("/admin/notify-channels", get(list_notify_channels).post(create_notify_channel))
        .route("/admin/notify-channels/{id}", put(update_notify_channel).delete(delete_notify_channel))
        .route("/admin/notify-channels/{id}/test", post(test_notify_channel))
        .route("/admin/views/rename", post(rename_view))
        .route("/admin/jobs/batch-view", post(batch_update_job_view))
        .route("/admin/import-jenkins", post(import_jenkins));

    Router::new()
        .nest("/api", api)
        .fallback(static_handler)
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn static_handler(uri: Uri, headers: HeaderMap) -> Response {
    ci_webui::serve_asset(uri.path(), &headers)
}

async fn health(State(state): State<AppState>) -> ApiResult<Json<HealthResponse>> {
    let job_count = state.storage.list_jobs().await?.len();
    Ok(Json(HealthResponse {
        name: APP_NAME.to_string(),
        version: APP_VERSION.to_string(),
        uptime_secs: state.started_at.elapsed().as_secs(),
        active_builds: state.hub.active_count(),
        queued_builds: state.runner.queued_count(),
        max_executors: state.runner.max_executors(),
        job_count,
    }))
}

async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<LoginRequest>,
) -> ApiResult<Json<AuthResponse>> {
    if !state.auth_limiter.check(&addr.ip().to_string()) {
        return Err(ApiError(AppError::RateLimited("请求过于频繁，请稍后再试".into())));
    }
    let user = state
        .storage
        .get_user_by_username(&req.username)
        .await?
        .ok_or_else(|| ApiError(AppError::Unauthorized("用户名或密码错误".into())))?;
    if user.disabled || !verify_password(&req.password, &user.password_hash) {
        return Err(ApiError(AppError::Unauthorized("用户名或密码错误".into())));
    }
    let token = state
        .jwt
        .issue(user.id, &user.username, user.role, &user.access_roles)?;
    Ok(Json(AuthResponse {
        token,
        username: user.username,
        role: user.role,
        access_roles: user.access_roles,
    }))
}

async fn change_password(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<ChangePasswordRequest>,
) -> ApiResult<StatusCode> {
    let user_id = Uuid::parse_str(&claims.sub)
        .map_err(|_| ApiError(AppError::Unauthorized("invalid subject".into())))?;
    let user = state
        .storage
        .get_user(user_id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("用户不存在".into())))?;
    if !verify_password(&req.current_password, &user.password_hash) {
        return Err(ApiError(AppError::Unauthorized("原密码错误".into())));
    }
    if req.new_password.len() < 6 {
        return Err(ApiError(AppError::Validation("新密码至少 6 位".into())));
    }
    let _ = hash_password(&req.new_password)?;
    state
        .storage
        .update_user(
            user_id,
            &UpdateUserRequest {
                role: None,
                access_roles: None,
                disabled: None,
                password: Some(req.new_password),
            },
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_jobs(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
) -> ApiResult<Json<Vec<JobSummary>>> {
    let jobs = state.storage.list_jobs().await?;
    let mut out = Vec::new();
    for job in jobs {
        if !state.can_view_job(&claims, &job.name).await {
            continue;
        }
        let last_build = state.storage.get_last_build_for_job(job.id).await?;
        let active_build_id = state.hub.active_build_for_job(job.id);
        out.push(JobSummary {
            job,
            last_build,
            active_build_id,
        });
    }
    Ok(Json(out))
}

async fn get_job(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<Json<JobSummary>> {
    let job = state
        .storage
        .get_job(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("任务不存在".into())))?;
    if !state.can_view_job(&claims, &job.name).await {
        return Err(ApiError(AppError::Forbidden("无权访问该任务".into())));
    }
    let last_build = state.storage.get_last_build_for_job(job.id).await?;
    let active_build_id = state.hub.active_build_for_job(job.id);
    Ok(Json(JobSummary {
        job,
        last_build,
        active_build_id,
    }))
}

async fn create_job(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<UpsertJobRequest>,
) -> ApiResult<(StatusCode, Json<ci_common::Job>)> {
    require_admin(&claims)?;
    let job = state.storage.create_job(&req).await?;
    Ok((StatusCode::CREATED, Json(job)))
}

async fn update_job(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
    Json(req): Json<UpsertJobRequest>,
) -> ApiResult<Json<ci_common::Job>> {
    require_admin(&claims)?;
    let job = state.storage.update_job(id, &req).await?;
    Ok(Json(job))
}

async fn delete_job(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<StatusCode> {
    require_admin(&claims)?;
    state.storage.delete_job(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn trigger_build(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
    Json(req): Json<TriggerBuildRequest>,
) -> ApiResult<(StatusCode, Json<TriggerBuildResponse>)> {
    let job = state
        .storage
        .get_job(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("任务不存在".into())))?;
    if !job.enabled {
        return Err(ApiError(AppError::BadRequest("任务已禁用".into())));
    }
    if !state.can_build_job(&claims, &job.name).await {
        return Err(ApiError(AppError::Forbidden("无权触发该任务构建".into())));
    }
    let build = state
        .runner
        .enqueue_build(job, claims.username, "manual".into(), req.git_branch, req.params)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(TriggerBuildResponse { build })))
}

#[derive(Debug, Deserialize)]
struct LimitQuery {
    limit: Option<i64>,
}

async fn list_job_builds(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
    Query(q): Query<LimitQuery>,
) -> ApiResult<Json<Vec<ci_common::Build>>> {
    let job = state
        .storage
        .get_job(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("任务不存在".into())))?;
    if !state.can_view_job(&claims, &job.name).await {
        return Err(ApiError(AppError::Forbidden("无权访问该任务".into())));
    }
    Ok(Json(
        state.storage.list_builds_for_job(id, q.limit.unwrap_or(30)).await?,
    ))
}

async fn list_recent_builds(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Query(q): Query<LimitQuery>,
) -> ApiResult<Json<Vec<ci_common::Build>>> {
    let builds = state.storage.list_recent_builds(q.limit.unwrap_or(60)).await?;
    let mut visible = Vec::with_capacity(builds.len());
    for b in builds {
        if state.can_view_job(&claims, &b.job_name).await {
            visible.push(b);
        }
    }
    Ok(Json(visible))
}

async fn get_build(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<Json<ci_common::Build>> {
    let build = state
        .storage
        .get_build(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("构建记录不存在".into())))?;
    if !state.can_view_job(&claims, &build.job_name).await {
        return Err(ApiError(AppError::Forbidden("无权查看该构建记录".into())));
    }
    Ok(Json(build))
}

async fn cancel_build(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let build = state
        .storage
        .get_build(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("构建记录不存在".into())))?;
    if !state.can_build_job(&claims, &build.job_name).await {
        return Err(ApiError(AppError::Forbidden("无权取消该构建".into())));
    }
    let cancelled = state.hub.cancel_build(id);
    Ok(Json(serde_json::json!({ "cancelled": cancelled })))
}

#[derive(Debug, Deserialize)]
struct BuildLogQuery {
    tail: Option<usize>,
    before: Option<usize>,
    limit: Option<usize>,
}

async fn get_build_log(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
    Query(query): Query<BuildLogQuery>,
) -> ApiResult<Response> {
    use std::collections::VecDeque;
    use tokio::io::{AsyncBufReadExt, BufReader};

    let build = state
        .storage
        .get_build(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("构建记录不存在".into())))?;
    if !state.can_view_job(&claims, &build.job_name).await {
        return Err(ApiError(AppError::Forbidden("无权查看该构建日志".into())));
    }

    // No pagination query => return the full log (used by direct download).
    if query.tail.is_none() && query.before.is_none() {
        let content = tokio::fs::read_to_string(&build.log_path)
            .await
            .unwrap_or_default();
        return Ok((StatusCode::OK, [("content-type", "text/plain; charset=utf-8")], content).into_response());
    }

    let file = match tokio::fs::File::open(&build.log_path).await {
        Ok(f) => f,
        Err(_) => {
            return Ok((
                StatusCode::OK,
                [
                    ("content-type", "text/plain; charset=utf-8".to_string()),
                    ("x-anvil-total-lines", "0".to_string()),
                    ("x-anvil-start-line", "1".to_string()),
                    ("x-anvil-end-line", "0".to_string()),
                    ("x-anvil-has-more", "false".to_string()),
                ],
                String::new(),
            )
                .into_response());
        }
    };

    let cap = query
        .tail
        .or(query.limit)
        .unwrap_or(400)
        .clamp(1, 5000);
    let before = query.before.filter(|b| *b > 0);

    let mut lines = BufReader::new(file).lines();
    let mut ring: VecDeque<(usize, String)> = VecDeque::with_capacity(cap + 1);
    let mut total: usize = 0;

    while let Ok(Some(line)) = lines.next_line().await {
        total += 1;
        let in_window = match before {
            Some(b) => total < b,
            None => true,
        };
        if in_window {
            if ring.len() >= cap {
                ring.pop_front();
            }
            ring.push_back((total, line));
        }
    }

    let start_line = ring.front().map(|(n, _)| *n).unwrap_or(1);
    let end_line = ring.back().map(|(n, _)| *n).unwrap_or(0);
    let has_more = !ring.is_empty() && start_line > 1;
    let body = ring
        .into_iter()
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n");

    Ok((
        StatusCode::OK,
        [
            ("content-type", "text/plain; charset=utf-8".to_string()),
            ("x-anvil-total-lines", total.to_string()),
            ("x-anvil-start-line", start_line.to_string()),
            ("x-anvil-end-line", end_line.to_string()),
            ("x-anvil-has-more", has_more.to_string()),
        ],
        body,
    )
        .into_response())
}

async fn build_log_sse(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>> {
    let build = state
        .storage
        .get_build(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("构建记录不存在".into())))?;
    if !state.can_view_job(&claims, &build.job_name).await {
        return Err(ApiError(AppError::Forbidden("无权查看该构建日志".into())));
    }

    let (initial, live_rx) = if let Some(ch) = state.hub.get_log_channel(id) {
        let (mut snap, done, rx) = ch.snapshot_and_subscribe();
        if let Some((status, exit_code, duration_ms)) = done {
            snap.push(LogEvent::Done {
                status,
                exit_code,
                duration_ms,
            });
            (snap, None)
        } else {
            (snap, Some(rx))
        }
    } else {
        let text = tokio::fs::read_to_string(&build.log_path)
            .await
            .unwrap_or_default();
        let mut events: Vec<LogEvent> = text
            .lines()
            .enumerate()
            .map(|(seq, l)| LogEvent::Line {
                seq,
                text: l.to_string(),
            })
            .collect();
        events.push(LogEvent::Done {
            status: build.status,
            exit_code: build.exit_code,
            duration_ms: build.duration_ms.unwrap_or(0),
        });
        (events, None)
    };

    let init_stream = futures_util::stream::iter(initial.into_iter().map(|ev| {
        Ok::<Event, Infallible>(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
    }));

    let tail_stream = match live_rx {
        Some(rx) => BroadcastStream::new(rx)
            .filter_map(|res| async move {
                res.ok().map(|ev| {
                    Ok::<Event, Infallible>(
                        Event::default().data(serde_json::to_string(&ev).unwrap_or_default()),
                    )
                })
            })
            .boxed(),
        None => futures_util::stream::empty().boxed(),
    };

    let combined = init_stream.chain(tail_stream);
    Ok(Sse::new(combined).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("keepalive")))
}

async fn build_log_ws(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    let build = state
        .storage
        .get_build(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("构建记录不存在".into())))?;
    if !state.can_view_job(&claims, &build.job_name).await {
        return Err(ApiError(AppError::Forbidden("无权查看该构建日志".into())));
    }
    Ok(ws.on_upgrade(move |mut socket| async move {
        use axum::extract::ws::Message;
        let Some(ch) = state.hub.get_log_channel(id) else {
            let text = tokio::fs::read_to_string(&build.log_path).await.unwrap_or_default();
            for (seq, line) in text.lines().enumerate() {
                let ev = LogEvent::Line { seq, text: line.to_string() };
                let _ = socket.send(Message::Text(serde_json::to_string(&ev).unwrap_or_default().into())).await;
            }
            let done = LogEvent::Done {
                status: build.status,
                exit_code: build.exit_code,
                duration_ms: build.duration_ms.unwrap_or(0),
            };
            let _ = socket.send(Message::Text(serde_json::to_string(&done).unwrap_or_default().into())).await;
            return;
        };

        let (snap, done, mut rx) = ch.snapshot_and_subscribe();
        for ev in snap {
            if socket.send(Message::Text(serde_json::to_string(&ev).unwrap_or_default().into())).await.is_err() {
                return;
            }
        }
        if let Some((status, exit_code, duration_ms)) = done {
            let ev = LogEvent::Done { status, exit_code, duration_ms };
            let _ = socket.send(Message::Text(serde_json::to_string(&ev).unwrap_or_default().into())).await;
            return;
        }
        while let Ok(ev) = rx.recv().await {
            let is_done = matches!(ev, LogEvent::Done { .. });
            if socket.send(Message::Text(serde_json::to_string(&ev).unwrap_or_default().into())).await.is_err() {
                break;
            }
            if is_done {
                break;
            }
        }
    })
    .into_response())
}

async fn gitlab_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<GitLabWebhookPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if let Some(ref expected) = state.gitlab_token {
        let got = headers
            .get("X-Gitlab-Token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if got != expected {
            return Err(ApiError(AppError::Unauthorized("invalid X-Gitlab-Token".into())));
        }
    }

    let branch = payload
        .git_ref
        .as_deref()
        .map(|r| r.trim_start_matches("refs/heads/").to_string());
    let repo_http = payload.project.as_ref().and_then(|p| p.git_http_url.as_deref());
    let repo_ssh = payload.project.as_ref().and_then(|p| p.git_ssh_url.as_deref());
    let user = payload.user_name.unwrap_or_else(|| "gitlab".into());

    let jobs = state.storage.list_jobs().await?;
    let mut triggered = Vec::new();
    for job in jobs {
        if !job.enabled {
            continue;
        }
        let matches_repo = job.git_url.as_deref().map(|u| {
            repo_http == Some(u) || repo_ssh == Some(u)
        }).unwrap_or(false);
        let matches_branch = branch.as_deref().map(|b| b == job.git_branch).unwrap_or(true);
        if matches_repo && matches_branch {
            let build = state
                .runner
                .enqueue_build(job.clone(), user.clone(), "gitlab".into(), branch.clone(), BTreeMap::new())
                .await?;
            triggered.push(build.id);
        }
    }

    Ok(Json(serde_json::json!({ "triggered": triggered })))
}

async fn list_users(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
) -> ApiResult<Json<Vec<ci_common::User>>> {
    require_admin(&claims)?;
    Ok(Json(state.storage.list_users().await?))
}

async fn create_user(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<CreateUserRequest>,
) -> ApiResult<(StatusCode, Json<ci_common::User>)> {
    require_admin(&claims)?;
    Ok((StatusCode::CREATED, Json(state.storage.create_user(&req).await?)))
}

async fn update_user(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
    Json(req): Json<UpdateUserRequest>,
) -> ApiResult<Json<ci_common::User>> {
    require_admin(&claims)?;
    Ok(Json(state.storage.update_user(id, &req).await?))
}

async fn delete_user(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<StatusCode> {
    require_admin(&claims)?;
    state.storage.delete_user(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_roles(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
) -> ApiResult<Json<Vec<RbacRole>>> {
    require_admin(&claims)?;
    Ok(Json(state.storage.list_rbac_roles().await?))
}

async fn upsert_role(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(role): Json<RbacRole>,
) -> ApiResult<StatusCode> {
    require_admin(&claims)?;
    state.storage.upsert_rbac_role(&role).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_ssh_targets(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
) -> ApiResult<Json<Vec<ci_common::SshTarget>>> {
    require_admin(&claims)?;
    Ok(Json(state.storage.list_ssh_targets().await?))
}

async fn create_ssh_target(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<UpsertSshTargetRequest>,
) -> ApiResult<(StatusCode, Json<ci_common::SshTarget>)> {
    require_admin(&claims)?;
    Ok((
        StatusCode::CREATED,
        Json(state.storage.create_ssh_target(&req).await?),
    ))
}

async fn verify_ssh_target_draft(
    AuthUser(claims): AuthUser,
    Json(req): Json<UpsertSshTargetRequest>,
) -> ApiResult<Json<VerifySshTargetResponse>> {
    require_admin(&claims)?;
    ci_storage::repos::ssh_targets::validate_ssh_request(&req, true)?;
    match ci_runner::executor::verify_ssh_credentials(
        req.host.trim(),
        req.port,
        req.username.trim(),
        req.auth_type,
        req.password.as_deref(),
        req.private_key.as_deref(),
        req.key_passphrase.as_deref(),
        req.key_path.as_deref(),
    )
    .await
    {
        Ok(detail) => Ok(Json(VerifySshTargetResponse {
            ok: true,
            message: "校验通过".into(),
            detail: Some(detail),
        })),
        Err(e) => Ok(Json(VerifySshTargetResponse {
            ok: false,
            message: "校验失败".into(),
            detail: Some(e.to_string()),
        })),
    }
}

async fn verify_ssh_target_saved(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<Json<VerifySshTargetResponse>> {
    require_admin(&claims)?;
    let Some((target, secret)) = state.storage.get_ssh_target_with_secret(id).await? else {
        return Err(ci_common::AppError::NotFound("SSH 目标不存在".into()).into());
    };
    match ci_runner::executor::verify_ssh_credentials(
        &target.host,
        target.port,
        &target.username,
        secret.auth_type,
        secret.password.as_deref(),
        secret.private_key.as_deref(),
        secret.key_passphrase.as_deref(),
        secret.key_path.as_deref(),
    )
    .await
    {
        Ok(detail) => Ok(Json(VerifySshTargetResponse {
            ok: true,
            message: "校验通过".into(),
            detail: Some(detail),
        })),
        Err(e) => Ok(Json(VerifySshTargetResponse {
            ok: false,
            message: "校验失败".into(),
            detail: Some(e.to_string()),
        })),
    }
}

async fn delete_ssh_target(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<StatusCode> {
    require_admin(&claims)?;
    state.storage.delete_ssh_target(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_wechat(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
) -> ApiResult<Json<WeChatConfig>> {
    require_admin(&claims)?;
    Ok(Json(state.storage.get_wechat_config().await?))
}

async fn set_wechat(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(cfg): Json<WeChatConfig>,
) -> ApiResult<StatusCode> {
    require_admin(&claims)?;
    state.storage.set_wechat_config(&cfg).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn build_git_auth_status(state: &AppState) -> ApiResult<GitAuthStatus> {
    let cfg = state.storage.get_git_auth_config().await?;
    let host = normalize_git_host(&cfg.host);
    let has_token = !cfg.token.trim().is_empty();
    let jobs = state.storage.list_jobs().await?;
    let matched_jobs = jobs
        .iter()
        .filter(|j| {
            j.git_url
                .as_deref()
                .map(|url| git_auth_matches_host(&host, has_token, url))
                .unwrap_or(false)
        })
        .count();
    Ok(GitAuthStatus {
        host,
        username: cfg.username.trim().to_string(),
        has_token,
        matched_jobs,
    })
}

async fn get_git_auth_summary(
    State(state): State<AppState>,
    AuthUser(_claims): AuthUser,
) -> ApiResult<Json<GitAuthStatus>> {
    Ok(Json(build_git_auth_status(&state).await?))
}

async fn get_git_auth(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
) -> ApiResult<Json<GitAuthStatus>> {
    require_admin(&claims)?;
    Ok(Json(build_git_auth_status(&state).await?))
}

async fn set_git_auth(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<UpdateGitAuthRequest>,
) -> ApiResult<Json<GitAuthStatus>> {
    require_admin(&claims)?;
    let mut cfg = state.storage.get_git_auth_config().await?;
    cfg.host = normalize_git_host(&req.host);
    cfg.username = req.username.trim().to_string();
    if req.clear_token {
        cfg.token.clear();
    } else if !req.token.trim().is_empty() {
        cfg.token = req.token.trim().to_string();
    }
    state.storage.set_git_auth_config(&cfg).await?;
    Ok(Json(build_git_auth_status(&state).await?))
}

async fn verify_git_auth(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<GitAuthVerifyRequest>,
) -> ApiResult<Json<GitAuthVerifyResponse>> {
    require_admin(&claims)?;
    let stored = state.storage.get_git_auth_config().await?;
    let host_input = if req.host.trim().is_empty() {
        stored.host.as_str()
    } else {
        req.host.as_str()
    };
    let host = normalize_git_host(host_input);
    let username = if req.username.trim().is_empty() {
        stored.username.trim().to_string()
    } else {
        req.username.trim().to_string()
    };
    let token = if req.token.trim().is_empty() {
        stored.token.trim().to_string()
    } else {
        req.token.trim().to_string()
    };

    if token.is_empty() {
        return Ok(Json(GitAuthVerifyResponse {
            ok: false,
            method: "none".to_string(),
            host,
            account: None,
            message: "未提供 Access Token 或密码，请先填写后再校验".to_string(),
        }));
    }

    // 1. Try GitLab REST API (/api/v4/user) when host is specified.
    if !host.is_empty() {
        if let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
        {
            let url = format!("https://{host}/api/v4/user");
            if let Ok(resp) = client.get(&url).header("PRIVATE-TOKEN", &token).send().await {
                if resp.status().is_success() {
                    let body: serde_json::Value = resp.json().await.unwrap_or_default();
                    let uname = body.get("username").and_then(|v| v.as_str()).unwrap_or("");
                    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let account = if !uname.is_empty() && !name.is_empty() {
                        Some(format!("{name} (@{uname})"))
                    } else if !uname.is_empty() {
                        Some(uname.to_string())
                    } else {
                        Some(username.clone()).filter(|s| !s.is_empty())
                    };
                    return Ok(Json(GitAuthVerifyResponse {
                        ok: true,
                        method: "gitlab-api".to_string(),
                        host,
                        account,
                        message: "GitLab API 校验通过（Personal Access Token 可用）".to_string(),
                    }));
                }
            }
        }
    }

    // 2. Fall back to `git ls-remote --heads` against the given or matching HTTPS repository.
    let jobs = state.storage.list_jobs().await?;
    let test_url = if !req.test_repo_url.trim().is_empty() {
        Some(req.test_repo_url.trim().to_string())
    } else {
        jobs.iter()
            .filter_map(|j| j.git_url.as_ref())
            .find(|u| git_auth_matches_host(&host, true, u))
            .cloned()
    };

    let Some(repo_url) = test_url else {
        return Ok(Json(GitAuthVerifyResponse {
            ok: false,
            method: "none".to_string(),
            host: host.clone(),
            account: None,
            message: format!(
                "未能找到匹配 {} 的 HTTPS 构建流用于 git ls-remote 校验（且 GitLab API 未通过）",
                if host.is_empty() { "任意域名" } else { &host }
            ),
        }));
    };

    let effective_host = if host.is_empty() {
        extract_git_https_host(&repo_url).unwrap_or_default()
    } else {
        host.clone()
    };
    let effective_user = if username.is_empty() {
        "oauth2".to_string()
    } else {
        username.clone()
    };

    #[cfg(unix)]
    let askpass_path = {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("anvil-verify-askpass-{}.sh", Uuid::new_v4()));
        let script = "#!/bin/sh\ncase \"$1\" in\n  *Username*) printf '%s\\n' \"$ANVIL_GIT_USER\" ;;\n  *) printf '%s\\n' \"$ANVIL_GIT_PASS\" ;;\nesac\n";
        if std::fs::write(&path, script).is_ok() {
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
            Some(path)
        } else {
            None
        }
    };
    #[cfg(not(unix))]
    let askpass_path: Option<std::path::PathBuf> = None;

    let mut cmd = tokio::process::Command::new("git");
    cmd.args(["ls-remote", "--heads", &repo_url])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("ANVIL_GIT_USER", &effective_user)
        .env("ANVIL_GIT_PASS", &token);
    if let Some(ref p) = askpass_path {
        cmd.env("GIT_ASKPASS", p);
    }

    let res = tokio::time::timeout(Duration::from_secs(15), cmd.output()).await;
    if let Some(p) = askpass_path {
        let _ = std::fs::remove_file(p);
    }

    match res {
        Ok(Ok(out)) if out.status.success() => {
            let count = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count();
            Ok(Json(GitAuthVerifyResponse {
                ok: true,
                method: "git-ls-remote".to_string(),
                host: effective_host,
                account: Some(effective_user),
                message: format!("Git 拉取校验通过（检测到 {count} 个远程分支）"),
            }))
        }
        Ok(Ok(out)) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let detail = stderr.lines().next().unwrap_or("认证失败或仓库不可达");
            Ok(Json(GitAuthVerifyResponse {
                ok: false,
                method: "git-ls-remote".to_string(),
                host: effective_host,
                account: Some(effective_user),
                message: format!("校验失败：{detail}"),
            }))
        }
        Ok(Err(e)) => Ok(Json(GitAuthVerifyResponse {
            ok: false,
            method: "git-ls-remote".to_string(),
            host: effective_host,
            account: Some(effective_user),
            message: format!("无法执行 git 校验：{e}"),
        })),
        Err(_) => Ok(Json(GitAuthVerifyResponse {
            ok: false,
            method: "git-ls-remote".to_string(),
            host: effective_host,
            account: Some(effective_user),
            message: "校验超时（15s），请检查网络或 GitLab 地址".to_string(),
        })),
    }
}

async fn list_notify_channels(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
) -> ApiResult<Json<Vec<ci_common::NotifyChannel>>> {
    require_admin(&claims)?;
    Ok(Json(state.storage.list_notify_channels().await?))
}

async fn create_notify_channel(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<UpsertNotifyChannelRequest>,
) -> ApiResult<(StatusCode, Json<ci_common::NotifyChannel>)> {
    require_admin(&claims)?;
    Ok((
        StatusCode::CREATED,
        Json(state.storage.create_notify_channel(&req).await?),
    ))
}

async fn update_notify_channel(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
    Json(req): Json<UpsertNotifyChannelRequest>,
) -> ApiResult<Json<ci_common::NotifyChannel>> {
    require_admin(&claims)?;
    Ok(Json(state.storage.update_notify_channel(id, &req).await?))
}

async fn delete_notify_channel(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<StatusCode> {
    require_admin(&claims)?;
    state.storage.delete_notify_channel(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn test_notify_channel(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    AxumPath(id): AxumPath<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require_admin(&claims)?;
    let ch = state
        .storage
        .get_notify_channel(id)
        .await?
        .ok_or_else(|| ApiError(AppError::NotFound("通知渠道不存在".into())))?;
    let cfg = state.storage.get_wechat_config().await.unwrap_or_default();
    let client = reqwest::Client::new();
    send_test_notification(&client, &ch, &cfg.public_base_url).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn rename_view(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<RenameViewRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    require_admin(&claims)?;
    let updated = state.storage.rename_view(&req.from, &req.to).await?;
    Ok(Json(serde_json::json!({ "updated": updated })))
}

async fn batch_update_job_view(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<BatchViewRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    require_admin(&claims)?;
    let updated = state
        .storage
        .batch_update_job_view(&req.job_ids, &req.view_name, req.append)
        .await?;
    Ok(Json(serde_json::json!({ "updated": updated })))
}

async fn import_jenkins(
    State(state): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(req): Json<ImportJenkinsRequest>,
) -> ApiResult<Json<ci_common::ImportJenkinsResponse>> {
    require_admin(&claims)?;
    let resp = import_jenkins_home(&state.storage, Path::new(&req.jenkins_home), req.overwrite).await;
    Ok(Json(resp))
}
