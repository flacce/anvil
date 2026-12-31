use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ci_common::{
    AppError, AppResult, Build, BuildEvent, BuildStatus, GitAuthConfig, Job, SshTarget,
};
use ci_realtime::{BuildHub, BuildLogChannel};
use ci_storage::Storage;
use tokio::fs::{self, OpenOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::wechat::send_build_notification;

#[derive(Clone)]
pub struct BuildRunner {
    storage: Storage,
    hub: Arc<BuildHub>,
    http_client: reqwest::Client,
    workspaces_dir: PathBuf,
    logs_dir: PathBuf,
    semaphore: Arc<Semaphore>,
    max_executors: usize,
    queued: Arc<AtomicUsize>,
}

impl BuildRunner {
    pub fn new(
        storage: Storage,
        hub: Arc<BuildHub>,
        http_client: reqwest::Client,
        workspaces_dir: PathBuf,
        logs_dir: PathBuf,
        max_executors: usize,
    ) -> Self {
        let max_executors = max_executors.max(1);
        Self {
            storage,
            hub,
            http_client,
            workspaces_dir,
            logs_dir,
            semaphore: Arc::new(Semaphore::new(max_executors)),
            max_executors,
            queued: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn max_executors(&self) -> usize {
        self.max_executors
    }

    pub fn queued_count(&self) -> usize {
        self.queued.load(Ordering::Relaxed)
    }

    pub async fn enqueue_build(
        &self,
        job: Job,
        triggered_by: String,
        trigger_source: String,
        branch_override: Option<String>,
        mut params: BTreeMap<String, String>,
    ) -> AppResult<Build> {
        // Fill default parameter values defined on the job.
        for p in &job.params {
            params
                .entry(p.name.clone())
                .or_insert_with(|| p.default_value.clone());
        }

        let build_number = self.storage.next_build_number(job.id).await?;
        let job_log_dir = self.logs_dir.join(sanitize_dir_name(&job.name));
        fs::create_dir_all(&job_log_dir).await?;
        let log_path = job_log_dir
            .join(format!("{build_number}.log"))
            .to_string_lossy()
            .into_owned();

        let branch = branch_override
            .filter(|b| !b.trim().is_empty())
            .or_else(|| {
                if job.git_url.is_some() {
                    Some(job.git_branch.clone())
                } else {
                    None
                }
            });

        let build = self
            .storage
            .create_build(
                job.id,
                &job.name,
                build_number,
                &triggered_by,
                &trigger_source,
                branch.as_deref(),
                &params,
                &log_path,
            )
            .await?;

        let (log_ch, cancel_rx) = self.hub.register_build(job.id, build.id);
        self.hub.emit(BuildEvent::BuildQueued {
            build_id: build.id,
            job_id: job.id,
            job_name: job.name.clone(),
            build_number,
        });
        self.queued.fetch_add(1, Ordering::Relaxed);

        let runner = self.clone();
        let build_clone = build.clone();
        tokio::spawn(async move {
            runner
                .execute_build(job, build_clone, log_ch, cancel_rx)
                .await;
        });

        Ok(build)
    }

    async fn execute_build(
        self,
        job: Job,
        mut build: Build,
        log_ch: Arc<BuildLogChannel>,
        mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
    ) {
        let permit = tokio::select! {
            p = self.semaphore.clone().acquire_owned() => match p {
                Ok(p) => p,
                Err(_) => return,
            },
            _ = &mut cancel_rx => {
                self.queued.fetch_sub(1, Ordering::Relaxed);
                self.finish(&job, &mut build, &log_ch, BuildStatus::Aborted, None, 0).await;
                return;
            }
        };
        self.queued.fetch_sub(1, Ordering::Relaxed);

        let started = Instant::now();
        let _ = self.storage.mark_build_started(build.id).await;
        build.status = BuildStatus::Running;
        self.hub.emit(BuildEvent::BuildStarted {
            build_id: build.id,
            job_id: job.id,
            job_name: job.name.clone(),
            build_number: build.build_number,
        });

        let workspace = self.workspaces_dir.join(sanitize_dir_name(&job.name));
        let mut log_file = match OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&build.log_path)
            .await
        {
            Ok(f) => f,
            Err(e) => {
                log_ch.push_line(format!("[anvil] Failed to open log file: {e}"));
                let dur = started.elapsed().as_millis() as i64;
                self.finish(&job, &mut build, &log_ch, BuildStatus::Failed, None, dur)
                    .await;
                drop(permit);
                return;
            }
        };

        let _ = write_log(&mut log_file, &log_ch, format!(
            "\x1b[36m[anvil]\x1b[0m Build #{} of \x1b[1m{}\x1b[0m triggered by {} ({})",
            build.build_number, job.name, build.triggered_by, build.trigger_source
        )).await;

        if let Err(e) = fs::create_dir_all(&workspace).await {
            let _ = write_log(&mut log_file, &log_ch, format!("[anvil] Failed to create workspace: {e}")).await;
            let dur = started.elapsed().as_millis() as i64;
            self.finish(&job, &mut build, &log_ch, BuildStatus::Failed, None, dur)
                .await;
            drop(permit);
            return;
        }

        // Step 1: Optional Git sync
        if let Some(ref repo_url) = job.git_url.as_deref().filter(|u| !u.trim().is_empty()) {
            let branch = build
                .git_branch
                .as_deref()
                .unwrap_or(&job.git_branch);
            let _ = write_log(
                &mut log_file,
                &log_ch,
                format!("\x1b[34m[git]\x1b[0m Syncing {repo_url} (branch: {branch})"),
            )
            .await;

            let git_auth = self.storage.get_git_auth_config().await.unwrap_or_default();
            match sync_git_repo(&workspace, repo_url, branch, &git_auth, &mut log_file, &log_ch, &mut cancel_rx).await {
                Ok((commit, msg)) => {
                    let _ = self
                        .storage
                        .update_build_git_info(
                            build.id,
                            Some(branch),
                            commit.as_deref(),
                            msg.as_deref(),
                        )
                        .await;
                    build.git_commit = commit;
                    build.git_message = msg;
                }
                Err(status) => {
                    let dur = started.elapsed().as_millis() as i64;
                    self.finish(&job, &mut build, &log_ch, status, None, dur)
                        .await;
                    drop(permit);
                    return;
                }
            }
        }

        // Build env vars compatible with Jenkins scripts.
        let mut envs: BTreeMap<String, String> = build.params.clone();
        envs.insert("JOB_NAME".into(), job.name.clone());
        envs.insert("BUILD_NUMBER".into(), build.build_number.to_string());
        envs.insert("BUILD_ID".into(), build.build_number.to_string());
        envs.insert("JENKINS_NODE_COOKIE".into(), "dontKillMe".into());
        envs.insert("WORKSPACE".into(), workspace.to_string_lossy().into_owned());
        envs.insert("CI".into(), "true".into());
        if let Some(ref b) = build.git_branch {
            envs.insert("GIT_BRANCH".into(), b.clone());
        }
        if let Some(ref c) = build.git_commit {
            envs.insert("GIT_COMMIT".into(), c.clone());
        }

        let timeout = Duration::from_secs(job.timeout_secs.max(30));

        // Step 2: Optional Maven build step
        if let Some(ref mvn_args) = job.maven_args.as_deref().filter(|s| !s.trim().is_empty()) {
            let cmd_line = format!("mvn {mvn_args}");
            let _ = write_log(&mut log_file, &log_ch, format!("\x1b[35m[maven]\x1b[0m $ {cmd_line}")).await;
            match run_shell_command(&workspace, &cmd_line, &envs, timeout, &mut log_file, &log_ch, &mut cancel_rx).await {
                Ok(0) => {}
                Ok(code) => {
                    let dur = started.elapsed().as_millis() as i64;
                    self.finish(&job, &mut build, &log_ch, BuildStatus::Failed, Some(code), dur)
                        .await;
                    drop(permit);
                    return;
                }
                Err(status) => {
                    let dur = started.elapsed().as_millis() as i64;
                    self.finish(&job, &mut build, &log_ch, status, None, dur)
                        .await;
                    drop(permit);
                    return;
                }
            }
        }

        // Step 3: Main shell step
        if !job.shell_script.trim().is_empty() {
            let _ = write_log(&mut log_file, &log_ch, "\x1b[32m[shell]\x1b[0m Executing build script...").await;
            match run_shell_command(&workspace, &job.shell_script, &envs, timeout, &mut log_file, &log_ch, &mut cancel_rx).await {
                Ok(0) => {}
                Ok(code) => {
                    let dur = started.elapsed().as_millis() as i64;
                    self.finish(&job, &mut build, &log_ch, BuildStatus::Failed, Some(code), dur)
                        .await;
                    drop(permit);
                    return;
                }
                Err(status) => {
                    let dur = started.elapsed().as_millis() as i64;
                    self.finish(&job, &mut build, &log_ch, status, None, dur)
                        .await;
                    drop(permit);
                    return;
                }
            }
        }

        // Step 4: Optional SSH publish check (verifies connectivity/target metadata)
        if let Some(target_id) = job.ssh_target_id
            && let Ok(Some(target)) = self.storage.get_ssh_target(target_id).await
            && !target.remote_dir.is_empty()
        {
            let _ = write_log(
                &mut log_file,
                &log_ch,
                format!(
                    "\x1b[36m[ssh]\x1b[0m Publish target configured: {} ({}@{}:{}:{})",
                    target.name, target.username, target.host, target.port, target.remote_dir
                ),
            )
            .await;
            if let Err(e) = test_ssh_target(&target, &mut log_file, &log_ch).await {
                let _ = write_log(&mut log_file, &log_ch, format!("\x1b[31m[ssh]\x1b[0m {e}")).await;
            }
        }

        let dur = started.elapsed().as_millis() as i64;
        let _ = write_log(
            &mut log_file,
            &log_ch,
            format!("\x1b[32m[anvil]\x1b[0m Build finished successfully in {:.1}s", dur as f64 / 1000.0),
        )
        .await;
        self.finish(&job, &mut build, &log_ch, BuildStatus::Success, Some(0), dur)
            .await;
        drop(permit);
    }

    async fn finish(
        &self,
        job: &Job,
        build: &mut Build,
        _log_ch: &BuildLogChannel,
        status: BuildStatus,
        exit_code: Option<i32>,
        duration_ms: i64,
    ) {
        build.status = status;
        build.exit_code = exit_code;
        build.duration_ms = Some(duration_ms);
        let _ = self
            .storage
            .mark_build_finished(build.id, status, exit_code, duration_ms)
            .await;
        self.hub
            .complete_build(job.id, build.id, status, exit_code, duration_ms);
        self.hub.emit(BuildEvent::BuildFinished {
            build_id: build.id,
            job_id: job.id,
            job_name: job.name.clone(),
            build_number: build.build_number,
            status,
            duration_ms,
            exit_code,
        });

        // Multi-channel build notifications (WeChat Work Markdown / generic webhook)
        if let Ok(wx_cfg) = self.storage.get_wechat_config().await {
            let channels = self
                .storage
                .list_notify_channels()
                .await
                .unwrap_or_default();
            send_build_notification(&self.http_client, &wx_cfg, &channels, job, build).await;
        }

        // Apply build discarder retention policy
        if let Ok(removed) = self
            .storage
            .prune_builds_for_job(job.id, job.num_to_keep, job.days_to_keep)
            .await
        {
            for path in removed {
                let _ = fs::remove_file(path).await;
            }
        }

        // Evict in-memory log buffer after a short grace period so active viewers finish draining.
        let hub = self.hub.clone();
        let build_id = build.id;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            hub.evict_log_channel(build_id);
        });
    }
}

async fn write_log(
    file: &mut fs::File,
    ch: &BuildLogChannel,
    line: impl Into<String>,
) -> std::io::Result<()> {
    let line = line.into();
    file.write_all(line.as_bytes()).await?;
    file.write_all(b"\n").await?;
    file.flush().await?;
    ch.push_line(line);
    Ok(())
}

fn git_auth_matches(auth: &GitAuthConfig, repo_url: &str) -> bool {
    ci_common::git_auth_matches_host(&auth.host, !auth.token.trim().is_empty(), repo_url)
}

async fn sync_git_repo(
    workspace: &Path,
    repo_url: &str,
    branch: &str,
    git_auth: &GitAuthConfig,
    log_file: &mut fs::File,
    log_ch: &BuildLogChannel,
    cancel_rx: &mut tokio::sync::oneshot::Receiver<()>,
) -> Result<(Option<String>, Option<String>), BuildStatus> {
    let git_dir = workspace.join(".git");
    let mut envs = BTreeMap::new();
    envs.insert("GIT_TERMINAL_PROMPT".to_string(), "0".to_string());
    let timeout = Duration::from_secs(300);

    // Inject credentials via an ephemeral GIT_ASKPASS helper so secrets never enter logs, argv, or .git/config.
    let mut askpass_path: Option<PathBuf> = None;
    if git_auth_matches(git_auth, repo_url) {
        let user = if git_auth.username.trim().is_empty() {
            "oauth2"
        } else {
            git_auth.username.trim()
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script_path = std::env::temp_dir().join(format!("anvil-askpass-{}.sh", uuid::Uuid::new_v4()));
            let script = "#!/bin/sh\ncase \"$1\" in\n  *Username*) printf '%s\\n' \"$ANVIL_GIT_USER\" ;;\n  *) printf '%s\\n' \"$ANVIL_GIT_PASS\" ;;\nesac\n";
            if std::fs::write(&script_path, script).is_ok() {
                let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700));
                envs.insert("GIT_ASKPASS".to_string(), script_path.to_string_lossy().into_owned());
                envs.insert("ANVIL_GIT_USER".to_string(), user.to_string());
                envs.insert("ANVIL_GIT_PASS".to_string(), git_auth.token.clone());
                askpass_path = Some(script_path);
            }
        }
    }

    let cmd = if git_dir.exists() {
        format!(
            "git remote set-url origin '{repo_url}' && git fetch --prune origin '{branch}' && git checkout -f -B '{branch}' 'origin/{branch}' && git reset --hard 'origin/{branch}'"
        )
    } else {
        format!("git clone --branch '{branch}' --depth 50 '{repo_url}' .")
    };

    let code = run_shell_command(workspace, &cmd, &envs, timeout, log_file, log_ch, cancel_rx).await;
    if let Some(p) = askpass_path {
        let _ = std::fs::remove_file(p);
    }
    let code = code?;
    if code != 0 {
        return Err(BuildStatus::Failed);
    }

    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(workspace)
        .output()
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let msg = Command::new("git")
        .args(["log", "-1", "--pretty=%s"])
        .current_dir(workspace)
        .output()
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    Ok((commit, msg))
}

async fn run_shell_command(
    cwd: &Path,
    script: &str,
    envs: &BTreeMap<String, String>,
    timeout: Duration,
    log_file: &mut fs::File,
    log_ch: &BuildLogChannel,
    cancel_rx: &mut tokio::sync::oneshot::Receiver<()>,
) -> Result<i32, BuildStatus> {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", script]);
        c
    } else {
        let mut c = Command::new("bash");
        c.args(["-eo", "pipefail", "-c", script]);
        c
    };

    cmd.current_dir(cwd)
        .envs(envs)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = write_log(log_file, log_ch, format!("[anvil] Spawn error: {e}")).await;
            return Err(BuildStatus::Failed);
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let mut out_lines = stdout.map(|s| BufReader::new(s).lines());
    let mut err_lines = stderr.map(|s| BufReader::new(s).lines());

    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    let mut out_done = out_lines.is_none();
    let mut err_done = err_lines.is_none();

    loop {
        if out_done && err_done {
            break;
        }
        tokio::select! {
            _ = &mut *cancel_rx => {
                let _ = child.kill().await;
                let _ = write_log(log_file, log_ch, "\x1b[33m[anvil]\x1b[0m Build aborted by user").await;
                return Err(BuildStatus::Aborted);
            }
            _ = &mut deadline => {
                let _ = child.kill().await;
                let _ = write_log(log_file, log_ch, "\x1b[31m[anvil]\x1b[0m Build timed out").await;
                return Err(BuildStatus::Failed);
            }
            line = async {
                match out_lines.as_mut() {
                    Some(r) => r.next_line().await,
                    None => Ok(None),
                }
            }, if !out_done => {
                match line {
                    Ok(Some(l)) => {
                        let _ = write_log(log_file, log_ch, l).await;
                    }
                    _ => out_done = true,
                }
            }
            line = async {
                match err_lines.as_mut() {
                    Some(r) => r.next_line().await,
                    None => Ok(None),
                }
            }, if !err_done => {
                match line {
                    Ok(Some(l)) => {
                        let _ = write_log(log_file, log_ch, l).await;
                    }
                    _ => err_done = true,
                }
            }
        }
    }

    match child.wait().await {
        Ok(status) => Ok(status.code().unwrap_or(-1)),
        Err(e) => {
            let _ = write_log(log_file, log_ch, format!("[anvil] Wait error: {e}")).await;
            Err(BuildStatus::Failed)
        }
    }
}

async fn test_ssh_target(
    target: &SshTarget,
    log_file: &mut fs::File,
    log_ch: &BuildLogChannel,
) -> AppResult<()> {
    let detail = verify_ssh_tcp(&target.host, target.port).await?;
    let _ = write_log(
        log_file,
        log_ch,
        format!("\x1b[36m[ssh]\x1b[0m TCP reachable ({detail})"),
    )
    .await;
    Ok(())
}

async fn verify_ssh_tcp(host: &str, port: u16) -> AppResult<String> {
    let addr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let stream = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        tokio::net::TcpStream::connect(&addr),
    )
    .await
    .map_err(|_| AppError::Runner(format!("连接 {addr} 超时（4s）")))?
    .map_err(|e| AppError::Runner(format!("无法连接 {addr}: {e}")))?;
    let peer = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| addr);
    drop(stream);
    Ok(peer)
}

/// Validates SSH target credentials via TCP probe + OpenSSH login check.
/// Secrets are written only to ephemeral `0600`/`0700` temp files and removed immediately.
pub async fn verify_ssh_credentials(
    host: &str,
    port: u16,
    username: &str,
    auth_type: ci_common::SshAuthType,
    password: Option<&str>,
    private_key: Option<&str>,
    key_passphrase: Option<&str>,
    legacy_key_path: Option<&str>,
) -> AppResult<String> {
    let peer = verify_ssh_tcp(host, port).await?;
    let tmp_dir = std::env::temp_dir().join(format!("anvil-ssh-{}", uuid::Uuid::new_v4()));
    let _ = fs::create_dir_all(&tmp_dir).await;

    let mut cmd = Command::new("ssh");
    cmd.arg("-o")
        .arg("ConnectTimeout=6")
        .arg("-o")
        .arg("StrictHostKeyChecking=accept-new")
        .arg("-o")
        .arg("NumberOfPasswordPrompts=1")
        .arg("-o")
        .arg("ServerAliveInterval=3")
        .arg("-p")
        .arg(port.to_string())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    match auth_type {
        ci_common::SshAuthType::PrivateKey => {
            if let Some(pk) = private_key.map(str::trim).filter(|s| !s.is_empty()) {
                let key_file = tmp_dir.join("id_key");
                let mut content = pk.replace("\r\n", "\n");
                if !content.ends_with('\n') {
                    content.push('\n');
                }
                fs::write(&key_file, content.as_bytes())
                    .await
                    .map_err(|e| AppError::Runner(format!("写入临时私钥失败: {e}")))?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&key_file, std::fs::Permissions::from_mode(0o600));
                }
                cmd.arg("-i").arg(&key_file);
                if let Some(pp) = key_passphrase.filter(|s| !s.is_empty()) {
                    let ask = write_askpass_script(&tmp_dir).await?;
                    cmd.env("SSH_ASKPASS", &ask)
                        .env("SSH_ASKPASS_REQUIRE", "force")
                        .env("DISPLAY", "anvil:0")
                        .env("ANVIL_SSH_SECRET_VAL", pp);
                } else {
                    cmd.arg("-o").arg("BatchMode=yes");
                }
            } else if let Some(path) = legacy_key_path.filter(|s| !s.trim().is_empty()) {
                cmd.arg("-i").arg(path).arg("-o").arg("BatchMode=yes");
            } else {
                let _ = fs::remove_dir_all(&tmp_dir).await;
                return Err(AppError::BadRequest("请提供 SSH 私钥".into()));
            }
        }
        ci_common::SshAuthType::Password => {
            let Some(pw) = password.filter(|s| !s.is_empty()) else {
                let _ = fs::remove_dir_all(&tmp_dir).await;
                return Err(AppError::BadRequest("请提供 SSH 登录密码".into()));
            };
            let ask = write_askpass_script(&tmp_dir).await?;
            cmd.arg("-o")
                .arg("PubkeyAuthentication=no")
                .arg("-o")
                .arg("PreferredAuthentications=password,keyboard-interactive")
                .env("SSH_ASKPASS", &ask)
                .env("SSH_ASKPASS_REQUIRE", "force")
                .env("DISPLAY", "anvil:0")
                .env("ANVIL_SSH_SECRET_VAL", pw);
        }
    }

    cmd.arg(format!("{username}@{host}"))
        .arg("echo anvil_ssh_ok");

    let out = tokio::time::timeout(std::time::Duration::from_secs(12), cmd.output()).await;
    let _ = fs::remove_dir_all(&tmp_dir).await;

    let output = out
        .map_err(|_| AppError::Runner(format!("SSH 握手或认证超时（{host}:{port}）")))?
        .map_err(|e| AppError::Runner(format!("调用 ssh 命令失败: {e}")))?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if stdout.contains("anvil_ssh_ok") {
            return Ok(format!("SSH 登录认证成功（{peer}）"));
        }
        return Ok(format!("SSH 连通（{peer}）"));
    }

    let stderr = String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    let msg = if stderr.is_empty() {
        format!("exit code {:?}", output.status.code())
    } else {
        stderr
    };
    Err(AppError::Runner(format!("SSH 认证失败: {msg}")))
}

async fn write_askpass_script(tmp_dir: &std::path::Path) -> AppResult<std::path::PathBuf> {
    let ask = tmp_dir.join("askpass.sh");
    let body = "#!/bin/sh\nprintf '%s\\n' \"$ANVIL_SSH_SECRET_VAL\"\n";
    fs::write(&ask, body.as_bytes())
        .await
        .map_err(|e| AppError::Runner(format!("创建 SSH_ASKPASS 辅助脚本失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&ask, std::fs::Permissions::from_mode(0o700));
    }
    Ok(ask)
}

pub fn sanitize_dir_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
