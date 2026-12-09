---
name: 'aura-api: the backend Aura API (from PR #791)'
overview: 'Add repos/aura-api, a new Cargo workspace whose service owns Aura''s server-side config (database, Resend, Blob, gateway, auth), checks sign-ins through aura-gateway, and serves health plus authenticated Postgres requests through aura-db. Wire it into CI, the merge queue and the docs, and replace PR #791.'
created_at: 2026-12-09T05:33:26Z
author: 5cdb4b7954937d9780274d8e1c552a8f2e30fa98c3651a48ef9365f6aa48aaab
model: claude/claude-opus-5-5
machine: aura-rus763-5cdb
todos:
- id: start
  content: Start a fresh branch for aura-api
  status: pending
- id: crate
  content: 'Write repos/aura-api: workspace, config, auth, accounts, routes, main, tests, README, .env.example, changelog'
  status: pending
- id: gateway
  content: Add GET /v1/auth/me to aura-gateway with tests, api.md and a changelog fragment
  status: pending
- id: plumbing
  content: Queue check, harness queue tests, changelog Project, CLI, CI workflow, CODEOWNERS, READMEs, monorepo.md, postgres-migration.md D12
  status: pending
- id: verify
  content: fmt, clippy -D warnings and tests for aura-api, gateway and the touched harness crates
  status: pending
- id: ship
  content: 'Ship through the merge queue, close PR #791 with a pointer, report'
  status: pending
---

# aura-api: the backend Aura API (from PR #791)

Add repos/aura-api, a new Cargo workspace whose service owns Aura's server-side config (database, Resend, Blob, gateway, auth), checks sign-ins through aura-gateway, and serves health plus authenticated Postgres requests through aura-db. Wire it into CI, the merge queue and the docs, and replace PR #791.

## Todos

- [ ] Start a fresh branch for aura-api
- [ ] Write repos/aura-api: workspace, config, auth, accounts, routes, main, tests, README, .env.example, changelog
- [ ] Add GET /v1/auth/me to aura-gateway with tests, api.md and a changelog fragment
- [ ] Queue check, harness queue tests, changelog Project, CLI, CI workflow, CODEOWNERS, READMEs, monorepo.md, postgres-migration.md D12
- [ ] fmt, clippy -D warnings and tests for aura-api, gateway and the touched harness crates
- [ ] Ship through the merge queue, close PR #791 with a pointer, report

<!-- end of generated header: edit below -->

## What PR #791 gives us

PR #791 ("Share coordinator state across desktop and the native Rust/wgpu iOS app") is a 100-file PR, mostly the iOS app, `aura-client`, `aura-ui-wgpu` and desktop changes. It conflicts with main and is 270+ commits behind. Its backend part is the `aura-account` crate's **directory** mode: one HTTPS origin that checks a zOS token, looks the user's personal org up in Postgres with `aura_db::find_personal_org`, and routes account requests onward.

- **Kept:** the directory idea (verify the bearer, resolve the tenant in Postgres via aura-db); the `Identity` trait seam so auth can be stubbed in tests; the short-lived cache of *fingerprints* of successful token checks (never the token itself); bearer parsing; upstream errors mapped to 401/403/502/503.
- **Changed:** the token is checked by **aura-gateway** (which already validates zOS JWTs) instead of calling zOS `/api/users/current` directly; it is a standalone service in `repos/aura-api`, not a harness crate depending on `aura-app`; config is one typed module instead of scattered `std::env::var` calls.
- **Dropped:** the owner-hub (`aura-account` serving a harness session), its command journal and projection, placement, the iOS/mobile app, `aura-client`, the wgpu split and the desktop changes. Those are client/harness work, not the backend API. #791 is closed with a pointer to the new PR.

## The service

`repos/aura-api`, its own workspace (like aura-db and zui: own `Cargo.lock`, `clippy.toml`, changelog, no `workspace-hack`, so no `cargo hakari`). One crate `aura-api` with a lib and the `aura-api` binary. axum 0.8, tokio, reqwest (rustls), thiserror, anyhow only in `main.rs`.

- `config/`: `Config::from_lookup` / `from_env`, covering listen address (`PORT`, `AURA_API_LISTEN`), database (`DATABASE_URL`, `AURA_DB_*` via `aura_db::DbConfig`), gateway (`AURA_GATEWAY_URL`, timeout), auth (cache TTL, `CORS_ORIGINS`), Resend (`RESEND_API_KEY`, `RESEND_FROM`) and Blob (`BLOB_READ_WRITE_TOKEN`). Secrets are a `Secret` newtype whose `Debug` is redacted; errors name the variable, never the value.
- `auth/`: `Identity` trait; `GatewayIdentity` calls the gateway's new `GET /v1/auth/me` with the caller's bearer and a timeout; `Authenticator` caches SHA-256 fingerprints of good tokens for a short TTL; a `Caller` extractor.
- `accounts`: `Accounts` trait over aura-db (`ensure_personal_org`, `find_personal_org`, a ping), so routes test without Postgres.
- `routes/`: `GET /health` (liveness), `GET /health/ready` (database and gateway, with timeouts), `POST /v1/sign-in` (personal org created on first sign-in, D5), `GET /v1/me`. JSON errors in the gateway's `{"error":{"code","message"}}` shape. Request timeout, body limit, CORS and tracing layers. Graceful shutdown.
- `.env.example` (names only), README with the decisions and deploy notes, room left for the uploads route (Blob config present; route is the next task).

## Gateway change

aura-gateway gets `GET /v1/auth/me`, behind its existing `AuthUser` extractor, returning `{"user_id": "<zOS id>"}`. That is how aura-api "connects to the gateway" for auth without holding the JWT secrets. Tests and `docs/api.md` updated.

## Repo plumbing

- `.aura/queue-check.sh`: an `api` project (`repos/aura-api`): fmt, clippy `-D warnings`, build and test when it changes, when aura-db changes (it uses aura-db by path), and when everything runs. Harness `tests/it/queue_check/` gets an `api.rs` like `zui.rs`/`billing.rs`, and `clippy.rs` lists it.
- `Project::API` in `aura-exec-merge-queue`'s changelog projects and `aura changelog --project aura-api`.
- `.github/ci-workflows/aura-api.yml` and its installed copy in `.github/workflows/`; CODEOWNERS; top README and `docs/README.md`; `docs/monorepo.md` 10.7c; `repos/aura-harness/docs/postgres-migration.md` section 2.5 and D12 name aura-api as the hosted data service.
- Changelog fragments in `repos/aura-api`, `repos/aura-gateway` and `repos/aura-harness`.

## Decisions

- Name: `aura-api` (user's choice), so it is never confused with the desktop app's hub.
- Auth goes through the gateway's `/v1/auth/me`; aura-api holds no zOS/Auth0 secrets. Successful checks are cached by token fingerprint for 60 s by default.
- aura-api never runs migrations; the schema is applied with `aura db migrate`.
- `DATABASE_URL` is required; Resend and Blob are optional until their routes exist.
- Not deployed. Deploy target suggested: Render, like the gateway.
