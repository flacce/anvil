# Anvil

Lightweight, single-binary CI/CD server built in Nightly Rust (`edition = "2024"`) with SQLite WAL persistence, RBAC, real-time ANSI log streaming (SSE & WebSocket), GitLab webhook triggers, WeChat Work Markdown notifications, SSH publish target checks, and a Jenkins Freestyle `config.xml` importer.

## Architecture

| Crate | Responsibility |
| --- | --- |
| `ci-common` | Shared domain models (`Job`, `Build`, `User`, `RbacRole`, `SshTarget`, `WeChatConfig`), unified `AppError` / `HttpStatus`, DTOs, and real-time event protocol (`BuildEvent` / `LogEvent`). |
| `ci-storage` | Async SQLite WAL storage (`sqlx`), Argon2id password hashing, HS256 JWT (`jsonwebtoken`), default RBAC roles (`admin`, `全部`, `backend`, `frontend`, `ops`), and CRUD repositories. |
| `ci-realtime` | `DashMap`-backed `BuildHub` with bounded ring-buffer log replay, broadcast fan-out, and per-build cancellation (`oneshot`). |
| `ci-runner` | Bounded-concurrency (`max_executors = 4`) local build runner, Git sync, optional Maven step, ANSI-preserving Shell step, SSH connectivity check, build discarder (`days_to_keep`/`num_to_keep`), multi-channel notifier (WeChat Work Markdown & generic JSON webhooks with per-job channel selection and test dispatch), and Jenkins Freestyle `config.xml` importer. |
| `ci-frontend` | Pure-Rust **Leptos 0.8 CSR** (`wasm32-unknown-unknown`) frontend built with Trunk, sharing domain DTOs directly with `ci-common` — includes typed dual-theme runtime CSS injection (`theme.rs`) with **Dark Aurora** (ice blue, mint teal, soft lavender) and **White Aurora** (creamy pearl mist, ice cyan, subtle sakura glow) frosted glass palettes, zero-timer **48×27** FBM aurora noise field canvas (`login_fx.rs`) painted natively per theme, keystroke-cadence SVG waveform, deterministic PNG grain overlay, CSS-variable pointer parallax, `AuthState`-driven submit physics, KPI strip with GPU beam bars, enlarged view tabs with inline search, abstract topbar **Aurora Telemetry** ribbon (rotating prism orbit, dual-layer harmonic SVG wave, live health spectrum bar), grid/table views with polished pill columns, view rename/delete/batch-move drawer, slide-over job editor with live execution summary, script templates, pure-Rust lint badges, field-level diff preview, accidental-close dirty guard, real-time Git credential hint & multi-channel notification picker, parameterized build trigger, build history, pure-Rust ANSI-colored live log terminal, `?build=<id>` deep linking, global activity feed, collapsible admin section (SSH targets, users & RBAC regex preview, Git credential host/account summary & live verification, notify channels with test send, Jenkins importer), custom checkboxes & confirm modal, and password change. |
| `ci-webui` | Compile-time embedded Trunk WASM/CSS/HTML/SVG bundle pre-compressed with Brotli/Gzip, `application/wasm` MIME type, SHA-256 `ETag`, `304 Not Modified`, and SPA fallback. |
| `ci-server` | Single-binary CLI (`anvil`) wiring Axum `0.8`, per-IP auth rate limiter (`20 req / 60s`), JWT + RBAC middleware, chunked build log API (`GET /api/builds/{id}/log?tail=&before=&limit=` with `X-Anvil-*` headers), Git credential summary (`GET /api/git-auth/summary`) & connectivity verification (`POST /api/admin/git-auth/verify`, GitLab `/api/v4/user` with `git ls-remote` fallback), GitLab webhook receiver (`POST /api/webhooks/gitlab`), SSE + WebSocket live logs, and graceful shutdown. |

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
# Build pure-Rust Leptos WASM frontend (requires wasm32-unknown-unknown & trunk)
cd crates/ci-frontend && trunk build --release && cd ../..

# Test and build single-binary server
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
| `ANVIL_SSH_SECRET` | *(persisted)* | Optional passphrase deriving the AES-256-GCM key for encrypted SSH passwords/private keys (auto-generated random key in `app_meta` if unset) |
| `ANVIL_GITLAB_TOKEN` | *(unset)* | Optional `X-Gitlab-Token` for `/api/webhooks/gitlab` |

## License

MIT
