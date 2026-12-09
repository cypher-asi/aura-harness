---
name: aura-api on Vercel
overview: Give aura-api a Vercel Rust-runtime entrypoint that serves every route, make its database pool serverless-friendly for Neon's pooled URL, move the docs and the desktop's AURA_API_URL off Render, verify locally, and land it.
created_at: 2026-12-09T07:30:24Z
author: d2ef90b8c99abce10ea81e3607e8e458579e4579994928de9381f45bb77e7240
model: claude/claude-opus-5-5
machine: aura-rus774-d2ef
todos:
- id: db-lazy
  content: 'aura-db: connect_lazy + changelog'
  status: pending
- id: api-app
  content: 'aura-api: app module (Host, build), file limit in AppState, main.rs uses it, tests'
  status: pending
- id: vercel-entry
  content: aura-api-vercel crate, api/aura-api-vercel.rs, vercel.json, .vercelignore, reqwest webpki roots
  status: pending
- id: docs
  content: README, .env.example, changelog for aura-api
  status: pending
- id: desktop
  content: 'Desktop AURA_API_URL: no Render default, docs, changelog'
  status: pending
- id: verify
  content: 'Local check: Postgres+TLS+PgBouncer, fake gateway, run Vercel binary, curl routes; fmt/clippy/test'
  status: pending
- id: ship
  content: Rebase on main and git_ship
  status: pending
---

# aura-api on Vercel

Give aura-api a Vercel Rust-runtime entrypoint that serves every route, make its database pool serverless-friendly for Neon's pooled URL, move the docs and the desktop's AURA_API_URL off Render, verify locally, and land it.

## Todos

- [ ] aura-db: connect_lazy + changelog
- [ ] aura-api: app module (Host, build), file limit in AppState, main.rs uses it, tests
- [ ] aura-api-vercel crate, api/aura-api-vercel.rs, vercel.json, .vercelignore, reqwest webpki roots
- [ ] README, .env.example, changelog for aura-api
- [ ] Desktop AURA_API_URL: no Render default, docs, changelog
- [ ] Local check: Postgres+TLS+PgBouncer, fake gateway, run Vercel binary, curl routes; fmt/clippy/test
- [ ] Rebase on main and git_ship

<!-- end of generated header: edit below -->

## Findings

- Vercel's Rust runtime (`@vercel/rust`, beta, Fluid compute) builds each `api/*.rs` that is a Cargo `[[bin]]` with `cargo build --bin <file stem>` from the project root and wraps it with `vercel_runtime` (2.4, with an axum `VercelLayer`). A `rewrites` rule sends every path to that one function, and the function sees the original path, so the axum router serves `/health`, `/v1/*` and uploads unchanged.
- Vercel Functions take request bodies of at most 4.5 MB (the 20 MiB beta is Node, Python and Bun only), and unstreamed responses of at most 4.5 MB. A 10 MiB upload cannot reach a Rust function. Closest workable option: on Vercel, files are capped at 4 MiB (images stay at 3.75 MiB), with aura-api's own `413 TOO_LARGE`; bigger files stay on the user's computer, and the desktop still sends the message from the local copy. The standalone server keeps 10 MiB. Direct client uploads to Blob are the follow-up if 10 MiB matters.
- `aura-prod.vercel.app` and `aura-api.vercel.app` both belong to someone else, so the deployment's address can't be guessed. Defaulting the desktop to a guessed host would send zOS tokens to a stranger, so the desktop gets no default: without `AURA_API_URL` uploads stay on the computer, and the README says to set it.
- Neon's `DATABASE_URL` (`...-pooler...?sslmode=require&channel_binding=require`) parses in sqlx 0.8. TLS is on, and `channel_binding` is ignored with a warning (SCRAM without binding, over TLS). Tenancy uses transaction-local `set_config`, which is safe behind PgBouncer's transaction mode.

## Changes

- **aura-db**: `connect_lazy(&DbConfig) -> PgPool`, the same pool without the proving connection. `connect` uses it after the proof. A changelog entry.
- **aura-api library**: a new `app` module, `build(config, Host) -> Router`, shared by both binaries. `Host::Server` proves the database at start and takes 10 MiB files. `Host::Vercel` connects lazily, so a cold start does no database round trip and `/health` and uploads still answer while the database is down, and it takes 4 MiB files. The file limit moves into `AppState`, so `PUT` and `GET` both use it.
- **reqwest** gets webpki roots alongside native roots, so HTTPS to the gateway and Blob doesn't depend on the function image's CA store.
- **New crate `crates/aura-api-vercel`**: its bin is `api/aura-api-vercel.rs`. It reads the config from the env, logs to stderr, and runs `vercel_runtime::run` over `VercelLayer` and the router. `vercel.json` adds the rewrite and `maxDuration`, and `.vercelignore` keeps `target/` out.
- **README**: Vercel deploy steps for 'aura prod' (Root Directory `repos/aura-api`, include files outside it, env vars), which Neon variables are used (only `DATABASE_URL`), what is missing (`BLOB_READ_WRITE_TOKEN`, optionally `AURA_GATEWAY_URL`), and the limits. The Render and migration steps are removed, and `.env.example` is updated.
- **Desktop (aura-harness)**: `aura_api_url()` becomes `Option`, with no Render default. `connect` logs that uploads stay local when it is unset. `docs/configuration.md`, `docs/attachments.md`, `.env.example` and the changelog are updated.

## Checks

- `cargo fmt`, `clippy -D warnings` and `test` in aura-api and aura-db, plus the touched harness crates.
- A local run of the Vercel binary under the runtime's dev mode (`VERCEL_DEV_PORT`, as `vercel dev` runs it). It sits behind a Postgres 16 with TLS and SCRAM, behind PgBouncer in transaction mode, reached with a Neon-shaped URL, and a fake gateway. The run curls `/health`, `/v1/sign-in`, `/v1/me` and the uploads routes. `vercel build` is also tried if the CLI runs without login.
