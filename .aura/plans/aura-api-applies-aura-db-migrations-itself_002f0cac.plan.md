---
name: aura-api applies aura-db migrations itself
overview: aura-api brings Neon's schema up to date with the DATABASE_URL Vercel gives it, the first time a request needs the database, with one migrator at a time even behind Neon's transaction-mode pooler, and readiness says plainly when the role can't create tables.
created_at: 2026-12-10T00:55:33Z
author: f42f081b34137d283fb85a41364ee10eea37451dd4661f2fe222eb04019730af
machine: local
todos:
- id: branch
  content: Start a fresh task branch
  status: completed
- id: aura-db
  content: 'Add schema.rs in aura-db: shared migrations, migrate, migrate_serialized with fast path and xact lock'
  status: completed
- id: db-tests
  content: Live aura-db tests (fresh, concurrent, no CREATE, pre-migrated) against a local Postgres
  status: completed
- id: api-schema
  content: aura-api Schema gate used by PgAccounts and PgDevices; readiness wording test
  status: completed
- id: docs
  content: README decisions and changelog entries for aura-db and aura-api
  status: completed
- id: checks
  content: fmt, clippy, tests and file size in both projects
  status: completed
- id: ship
  content: 'Ship through the merge queue (blocked: main''s aura-desktop graph_pinned test fails, and an aura-db change runs the harness tests)'
  status: pending
- id: live
  content: Live checks on api.aura.ai with the throwaway zauth key, then revoke its sessions
  status: pending
---

# aura-api applies aura-db migrations itself

aura-api brings Neon's schema up to date with the DATABASE_URL Vercel gives it, the first time a request needs the database, with one migrator at a time even behind Neon's transaction-mode pooler, and readiness says plainly when the role can't create tables.

## Todos

- [x] Start a fresh task branch
- [x] Add schema.rs in aura-db: shared migrations, migrate, migrate_serialized with fast path and xact lock
- [x] Live aura-db tests (fresh, concurrent, no CREATE, pre-migrated) against a local Postgres
- [x] aura-api Schema gate used by PgAccounts and PgDevices; readiness wording test
- [x] README decisions and changelog entries for aura-db and aura-api
- [x] fmt, clippy, tests and file size in both projects
- [ ] Ship through the merge queue (blocked: main's aura-desktop graph_pinned test fails, and an aura-db change runs the harness tests)
- [ ] Live checks on api.aura.ai with the throwaway zauth key, then revoke its sessions

<!-- end of generated header: edit below -->

## Why sign-in fails today

On https://api.aura.ai the zauth check passes, but `/v1/sign-in` and `/v1/me` answer 500 `DATABASE_ERROR`. Readiness shows `"database": "ok"` with `"accounts": "find the user"`, so the database answers but aura-db's tables aren't there. Nobody has Neon's `DATABASE_URL`, so aura-api must apply aura-db's migrations itself.

## Why aura-db's `migrate` can't simply be called

`aura_db::migrate` runs sqlx's `Migrator`, which serializes runners with a **session** advisory lock (`pg_advisory_lock`, later `pg_advisory_unlock`). Neon's `DATABASE_URL` goes through PgBouncer in transaction mode. There, each statement outside a transaction can land on a different server connection. The lock can then be taken on one server connection and the unlock sent to another, so a lock leaks and blocks every later migration. Each migration's own transaction is also separate, so two cold starts could interleave.

## The design: one transaction, a transaction-scoped lock

The work goes in a new aura-db function, `migrate_serialized(pool)`, in a new module `crates/aura-db/src/schema.rs`. `migrate` moves there too, unchanged in behavior and still re-exported. Both share one embedded migration list from `build.rs`.

1. **Fast path, no lock and no DDL.** If `_sqlx_migrations` exists (`to_regclass`) and every embedded version is recorded with `success` and a matching checksum, return. A warm database costs two small reads, and a least-privilege role whose schema the owner already applied never needs CREATE.
2. **Otherwise, one transaction does everything.** `BEGIN`, then `SELECT pg_advisory_xact_lock(<fixed key>)`, then sqlx's `Migrator::run_direct` on that transaction's connection, with `locking: false`. Each migration's own `BEGIN` becomes a SAVEPOINT inside it. Then `COMMIT`.
   - A transaction keeps one server connection even behind PgBouncer, and the xact lock is released by the commit or a rollback. Nothing can leak.
   - Concurrent cold starts block on the lock. When they get it, they find everything applied and commit nothing new. A wait past the statement timeout (30 s) fails that request only, and the next one retries.
   - All or nothing: a failing migration rolls the whole run back.
3. **No new destructive SQL.** Only the files in `crates/aura-db/migrations/` run, recorded in sqlx's `_sqlx_migrations` exactly as `aura db migrate` records them. Either tool can be used afterwards. A migration marked `no_tx` would be refused, since none exists and it can't run inside the transaction. A checksum mismatch or a dirty migration is an error, never a rewrite.
4. **Plain errors.** A Postgres `42501` (insufficient privilege) becomes `DbError::Query` with `what` = `"migrate: the database role can't create tables"`. Other failures become `what` = `"migrate"`, or `"wait for another migration"` on a timeout. `why` keeps the database's text for logs only.

## Wiring in aura-api

- A new `crates/aura-api/src/schema.rs` holds `Schema { pool, ready: tokio::sync::OnceCell<()> }` with `ensure()`. It calls `migrate_serialized` once per instance and caches only success. Concurrent requests in one instance wait for the same run. A failure is retried on the next request.
- `PgAccounts` (`sign_in`, `find`, `check_sign_in`) and `PgDevices` call `schema.ensure()` before their queries; both share one `Arc<Schema>` built in `app::build`. Uploads and `/health` don't touch the database and are unaffected.
- This applies to both hosts, the Vercel function and the server binary, and happens at the first database request, not at cold start, so `/health` stays instant.
- Readiness keeps its shape. `accounts` runs `ensure()` first, so `/health/ready` answers 503 with `"accounts": "migrate: the database role can't create tables"` when the role can't, and never with the database's message. On success it answers 200 with `"accounts": "ok"`.
- There is no opt-out setting. The fast path means an up-to-date database needs no CREATE privilege.

## Tests

- In aura-db, a live test in `tests/it/` (skipped without `AURA_DB_TEST_URL`, like the others) covers four cases:
  - `migrate_serialized` on a fresh schema applies everything, and a second run is the fast path.
  - Eight concurrent runs all succeed, with each version recorded once.
  - A role without CREATE gets the permission message.
  - A database already migrated by the owner works for that unprivileged role.
- I run it against a throwaway local Postgres (`initdb` and `pg_ctl` in `/tmp`, superuser admin URL).
- In aura-api, the fake accounts gain a "can't create tables" case to check readiness wording. `cargo fmt`, clippy with `-D warnings`, tests and the file size check run in both `repos/aura-db` and `repos/aura-api`.

## Docs and changelog

- In aura-api's README, the "No migrations" decision becomes "Migrations on first use": why, the lock design, the permission message, and what the user does then (run `aura db migrate` as the owner). The readiness row and the deploy check are updated too.
- aura-db's README notes `migrate_serialized`.
- Changelog entries go in `repos/aura-db/changelog.d/` and `repos/aura-api/changelog.d/`, named after the branch.

## Ship and check live

`git_start_task` ("aura-api applies migrations"), then build and `git_ship`, and wait for the merge and the Vercel deploy (polling `/health/ready`). Then on https://api.aura.ai:

- `/health/ready` should be 200.
- With a fresh zauth token from the throwaway key in `/tmp/zauth_key.json`, `POST /v1/sign-in` twice should give the same tenant, and `GET /v1/me` should match it.
- An image upload should answer 201, read back identical, and answer 401 without a token.
- Afterwards, revoke the identity's sessions (`POST /v1/session/revoke-all`) and confirm introspection answers 401.

If readiness names the permission message instead, the report says the user must run `aura db migrate` as Neon's owner role.
