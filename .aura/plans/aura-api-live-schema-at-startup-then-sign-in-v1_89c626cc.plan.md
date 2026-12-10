---
name: 'aura-api live: schema at startup, then sign-in, /v1/me, upload, readiness'
overview: 'Live https://api.aura.ai answers /health/ready with "accounts": "find the user" because Neon has no aura-db schema and aura-api never applies it. Make aura-api apply aura-db''s migrations itself, over a direct (unpooled) connection, then verify sign-in, /v1/me, a Blob upload and readiness live.'
created_at: 2026-12-10T10:01:03Z
author: 21669bf9908120f7a34e7110844c762d63cbf74f7bf052e716341a568930b48d
model: claude/claude-opus-5-5
machine: aura-rus827-2166
todos:
- id: schema
  content: Add Schema (once-per-process migrate over a direct connection) and wire it into PgAccounts and build
  status: pending
- id: config
  content: 'Config: migrations DbConfig from DATABASE_URL_UNPOOLED or DATABASE_URL minus -pooler, with unit tests'
  status: pending
- id: tests
  content: Live test against local Docker Postgres; fmt, clippy, test
  status: pending
- id: docs
  content: README, .env.example, changelog entry
  status: pending
- id: ship
  content: git_ship and wait for the merge and the Vercel deploy
  status: pending
- id: verify
  content: 'Live: readiness, sign-in, /v1/me, upload PUT/GET/401, delete test upload'
  status: pending
---

# aura-api live: schema at startup, then sign-in, /v1/me, upload, readiness

Live https://api.aura.ai answers /health/ready with "accounts": "find the user" because Neon has no aura-db schema and aura-api never applies it. Make aura-api apply aura-db's migrations itself, over a direct (unpooled) connection, then verify sign-in, /v1/me, a Blob upload and readiness live.

## Todos

- [ ] Add Schema (once-per-process migrate over a direct connection) and wire it into PgAccounts and build
- [ ] Config: migrations DbConfig from DATABASE_URL_UNPOOLED or DATABASE_URL minus -pooler, with unit tests
- [ ] Live test against local Docker Postgres; fmt, clippy, test
- [ ] README, .env.example, changelog entry
- [ ] git_ship and wait for the merge and the Vercel deploy
- [ ] Live: readiness, sign-in, /v1/me, upload PUT/GET/401, delete test upload

<!-- end of generated header: edit below -->

## What is failing

Main (`e0cf512ebe`) is deployed. Live, `/health` is 200, `/v1/me` without a token is 401, and `/health/ready` is 503 with `"database": "ok", "accounts": "find the user"`: the database answers but aura-db's tables are missing. PRs #947-#949 changed only the readiness check; nothing in aura-api runs `aura_db::migrate`, and its README says "aura-api never creates them".

## Fix: aura-api applies the schema itself

- New `crates/aura-api/src/schema.rs` with `Schema`: a `DbConfig` for migrations plus a `tokio::sync::OnceCell`. `Schema::ensure()` runs `aura_db::migrate` once per process on a one-connection pool, closes it, and retries on the next call after a failure.
- Migrations go over a direct connection, never Neon's PgBouncer pooler: sqlx's migrator holds a session advisory lock, which a transaction-mode pooler can't keep. The config reads `DATABASE_URL_UNPOOLED` (Neon's integration name) when set, else `DATABASE_URL` with Neon's `-pooler` taken out of the host, else `DATABASE_URL` as given. This lives in a new `config/migrations.rs` as a pure function with unit tests.
- `PgAccounts` holds the `Schema` and calls `ensure()` before `sign_in`, `find` and `check_sign_in`. Every database route goes through accounts first: devices get their tenant from it, and so will Notes. `ping` stays a plain database check.
- `Host::Server` runs `ensure()` in `build` before it serves, so a schema that can't be applied stops it, as a bad `DATABASE_URL` does. `Host::Vercel` stays lazy: `/health` and uploads never touch the database, and the first database request on an instance applies the schema (a handful of round trips once the schema is there).
- Readiness then reports `"accounts": "migrate"` when the schema can't be applied, and `ok` once it is.
- Update the README (Neon's variables, What must be in place, the Check step), `.env.example`, `ENV_VARS`, and add `changelog.d/aura-api-live-sign-in-v1-me-image-upload-rus827.md`.

## Tests

- Unit tests for the direct-URL choice: the unpooled variable wins, `-pooler` is stripped only from the host, and a non-Neon URL is kept.
- A live integration test in `tests/it/` that runs only when `AURA_DB_TEST_URL` is set. It checks that `ensure()` on an empty database creates the schema and a second call is a no-op. I'll run it locally against a Docker `postgres:17`.
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test` for `repos/aura-api`.

## Live verification after the deploy

- Watch the commit status for "Vercel - aura-api", then check `/health/ready` for 200 with `accounts: ok`.
- With a zauth access token (how RUS813 got one), run `POST /v1/sign-in`, `GET /v1/me`, then PUT and GET of a small PNG at `/v1/uploads/<id>/check.png` and a GET without a token for 401. Then delete the test upload. aura-api has no delete route, so this needs the Blob API with the store token or the dashboard; if I can't do it, I'll report the exact path.
- If something only the user can fix blocks this (a missing variable, or a role without DDL rights), I'll name it exactly.

## Decisions

- aura-api applies migrations itself, which reverses the README's "aura-api never creates them". The deploy has no other migration step, and COO2's brief expects it.
- Migrations run lazily on Vercel, on the first database request per instance, not at cold start. That keeps `/health` and uploads free of the database.
- I won't add a switch to turn migrations off. One can come later if a read-only role ever needs it.
