//! `anvil` single-binary CI/CD server entrypoint.

mod auth_mw;
mod cli;
mod routes;
mod state;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ci_common::{APP_NAME, APP_VERSION, DEFAULT_JWT_TTL_SECS};
use ci_realtime::BuildHub;
use ci_runner::{BuildRunner, import_jenkins_home};
use ci_storage::{JwtService, Storage, generate_random_password};
use clap::Parser;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use crate::cli::{AdminArgs, Cli, Command, ImportJenkinsArgs, ServeArgs};
use crate::routes::build_router;
use crate::state::{AppState, RateLimiter};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let cli = Cli::parse();
    match cli.command {
        Some(Command::Serve(args)) => run_serve(args).await?,
        Some(Command::Admin(args)) => run_admin(args).await?,
        Some(Command::ImportJenkins(args)) => run_import(args).await?,
        None => run_serve(cli.serve).await?,
    }
    Ok(())
}

async fn run_admin(args: AdminArgs) -> Result<(), Box<dyn std::error::Error>> {
    let storage = Storage::open(&args.db).await?;
    let (pw, generated) = match args.password.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => (p.to_string(), false),
        None => (generate_random_password(20), true),
    };
    let user = storage.upsert_admin_password(&args.user, &pw).await?;
    println!(
        "Updated admin `{}` (id: {}){}",
        user.username,
        user.id,
        if generated {
            format!(" with generated password: {pw}")
        } else {
            String::new()
        }
    );
    storage.close().await;
    Ok(())
}

async fn run_import(args: ImportJenkinsArgs) -> Result<(), Box<dyn std::error::Error>> {
    let storage = Storage::open(&args.db).await?;
    let resp = import_jenkins_home(&storage, &args.jenkins_home, args.overwrite).await;
    println!(
        "Imported: {}, Skipped: {}, Errors: {}",
        resp.imported.len(),
        resp.skipped.len(),
        resp.errors.len()
    );
    for e in resp.errors {
        eprintln!("  ERR: {e}");
    }
    storage.close().await;
    Ok(())
}

async fn run_serve(args: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    let storage = Storage::open(&args.db).await?;
    if let Some(generated_pw) = storage
        .seed_default_admin(&args.admin_user, args.admin_password.as_deref())
        .await?
    {
        tracing::warn!(
            username = %args.admin_user,
            password = %generated_pw,
            "seeded initial admin account with auto-generated password (save this now)"
        );
    }

    tokio::fs::create_dir_all(&args.workspaces_dir).await?;
    tokio::fs::create_dir_all(&args.logs_dir).await?;

    let jwt_secret = storage
        .get_or_create_jwt_secret(args.jwt_secret.as_deref())
        .await?;
    let jwt = JwtService::new(&jwt_secret, DEFAULT_JWT_TTL_SECS)?;
    let hub = Arc::new(BuildHub::new());
    let http_client = reqwest::Client::builder()
        .user_agent(concat!("anvil/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_default();

    let runner = BuildRunner::new(
        storage.clone(),
        hub.clone(),
        http_client,
        args.workspaces_dir.clone(),
        args.logs_dir.clone(),
        args.executors,
    );

    let state = AppState {
        storage: storage.clone(),
        jwt,
        hub,
        runner,
        started_at: Instant::now(),
        auth_limiter: Arc::new(RateLimiter::new(20, Duration::from_secs(60))),
        gitlab_token: args.gitlab_token.clone(),
    };

    let app = build_router(state);
    let listener = TcpListener::bind(args.bind).await?;
    tracing::info!(
        name = APP_NAME,
        version = APP_VERSION,
        bind = %args.bind,
        db = %args.db,
        executors = args.executors,
        "anvil server listening"
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    storage.close().await;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received, closing anvil");
}
