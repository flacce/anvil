use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "anvil", version, about = "Lightweight single-binary CI/CD server in Rust")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    #[command(flatten)]
    pub serve: ServeArgs,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Serve(ServeArgs),
    Admin(AdminArgs),
    ImportJenkins(ImportJenkinsArgs),
}

#[derive(Debug, Args, Clone)]
pub struct ServeArgs {
    #[arg(long, env = "ANVIL_BIND", default_value = "0.0.0.0:8081")]
    pub bind: SocketAddr,
    #[arg(long, env = "ANVIL_DB", default_value = "anvil.db")]
    pub db: String,
    #[arg(long, env = "ANVIL_WORKSPACES", default_value = "workspaces")]
    pub workspaces_dir: PathBuf,
    #[arg(long, env = "ANVIL_LOGS", default_value = "logs")]
    pub logs_dir: PathBuf,
    #[arg(long, env = "ANVIL_EXECUTORS", default_value_t = 4)]
    pub executors: usize,
    #[arg(long, env = "ANVIL_ADMIN_USER", default_value = "admin")]
    pub admin_user: String,
    #[arg(long, env = "ANVIL_ADMIN_PASSWORD")]
    pub admin_password: Option<String>,
    #[arg(long, env = "ANVIL_JWT_SECRET")]
    pub jwt_secret: Option<String>,
    #[arg(long, env = "ANVIL_GITLAB_TOKEN")]
    pub gitlab_token: Option<String>,
}

#[derive(Debug, Args)]
pub struct AdminArgs {
    #[arg(long, env = "ANVIL_DB", default_value = "anvil.db")]
    pub db: String,
    #[arg(long, default_value = "admin")]
    pub user: String,
    #[arg(long)]
    pub password: Option<String>,
}

#[derive(Debug, Args)]
pub struct ImportJenkinsArgs {
    #[arg(long, env = "ANVIL_DB", default_value = "anvil.db")]
    pub db: String,
    #[arg(long, default_value = "/data/jenkins")]
    pub jenkins_home: PathBuf,
    #[arg(long, default_value_t = false)]
    pub overwrite: bool,
}
