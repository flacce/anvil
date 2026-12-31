# Anvil

Lightweight, single-binary CI/CD server built in Nightly Rust (`edition = "2024"`) with SQLite WAL persistence, RBAC, real-time ANSI log streaming (SSE & WebSocket), GitLab webhook triggers, WeChat Work Markdown notifications, SSH publish target checks, and a Jenkins Freestyle `config.xml` importer.

## Architecture

| Crate | Responsibility |
| --- | --- |
| `ci-common` | Shared domain models (`Job`, `Build`, `User`, `RbacRole`, `SshTarget`, `WeChatConfig`), unified `AppError` / `HttpStatus`, DTOs, and real-time event protocol (`BuildEvent` / `LogEvent`). |
| `ci-storage` | Async SQLite WAL storage (`sqlx`), Argon2id password hashing, HS256 JWT (`jsonwebtoken`), default RBAC roles (`admin`, `全部`, `backend`, `frontend`, `ops`), and CRUD repositories. |
| `ci-realtime` | `DashMap`-backed `BuildHub` with bounded ring-buffer log replay, broadcast fan-out, and per-build cancellation (`oneshot`). |
| `ci-runner` | Bounded-concurrency (`max_executors = 4`) local build runner, Git sync, optional Maven step, ANSI-preserving Shell step, SSH connectivity check, build discarder (`days_to_keep`/`num_to_keep`), multi-channel notifier (WeChat Work Markdown & generic JSON webhooks with per-job channel selection and test dispatch), and Jenkins Freestyle `config.xml` importer. |
| `ci-webui` | Compile-time embedded dark-mode Cockpit WebUI (`index.html`, `style.css`, `app.js`, `favicon.svg`, `manifest.json`) pre-compressed with Brotli/Gzip, SHA-256 `ETag`, `304 Not Modified`, and SPA fallback — includes KPI strip, grid/table views, view rename & batch-move drawer, slide-over job editor with multi-channel notification picker, parameterized build trigger, build history, immersive ANSI-colored live log terminal, `?build=<id>` deep linking, global activity feed, collapsible admin section (SSH targets, users & RBAC regex preview, notify channels, Jenkins importer), custom dark checkboxes & confirm modal, and password change. |
| `ci-server` | Single-binary CLI (`anvil`) wiring Axum `0.8`, per-IP auth rate limiter (`20 req / 60s`), JWT + RBAC middleware, GitLab webhook receiver (`POST /api/webhooks/gitlab`), SSE + WebSocket live logs, and graceful shutdown. |

## CLI Usage

```bash
# Start server
anvil serve --bind 0.0.0.0:8081 --db anvil.db --executors 4

# Reset or create admin password
anvil admin --db anvil.db --user admin --password "your-secret"

# Import Freestyle jobs directly from Jenkins JENKINS_HOME
anvil import-jenkins --db anvil.db --jenkins-home /data/jenkins
```

## Build & Test

```bash
cargo test --workspace
cargo build --release --bin anvil
```

## Environment Variables

| Variable | Default | Description |
| --- | --- | --- |
| `ANVIL_BIND` | `0.0.0.0:8081` | HTTP/WS/SSE listen address |
| `ANVIL_DB` | `anvil.db` | SQLite database path |
| `ANVIL_WORKSPACES` | `workspaces` | Job workspace root directory |
| `ANVIL_LOGS` | `logs` | Build log root directory |
| `ANVIL_EXECUTORS` | `4` | Max concurrent builds |
| `ANVIL_ADMIN_USER` | `admin` | Initial admin username seeded on empty DB |
| `ANVIL_ADMIN_PASSWORD` | *(random)* | Initial admin password (auto-generated if unset) |
| `ANVIL_JWT_SECRET` | *(persisted)* | HS256 JWT secret (stored in `app_meta` if unset) |
| `ANVIL_GITLAB_TOKEN` | *(unset)* | Optional `X-Gitlab-Token` for `/api/webhooks/gitlab` |

## License

MIT
