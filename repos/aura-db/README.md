# aura-db

The Postgres data layer: its crates, schema, `sqlx` migrations and local
dev setup. A project of its own in the mono-repo (`docs/monorepo.md`,
section 10.7), with its own Cargo workspace and `Cargo.lock`:

- `crates/aura-db/`: the crate, with its `migrations/`;
- `dev-postgres/`: a local Postgres (`docker compose -f
  dev-postgres/compose.yaml up -d`, then
  `DATABASE_URL=postgres://aura:aura@127.0.0.1:5432/aura`).

Run `cargo` here (`cd repos/aura-db`).

- It depends on no harness crate and not on `workspace-hack`: the harness
  depends on it, by path.
- It builds and tests with no running Postgres (`SQLX_OFFLINE=true` with
  the committed `.sqlx/` data); tests that need a database run only when
  `DATABASE_URL` is set.
- Two ways to apply the schema, recorded the same way in
  `_sqlx_migrations`: `migrate` (`aura db migrate`, an operator's run)
  and `migrate_serialized`, for a service that migrates its own
  database as it serves (aura-api). The second first reads what is
  applied and does nothing more when it is all there; otherwise it runs
  as one transaction under `pg_advisory_xact_lock`, so many runners at
  once apply each migration once, even behind a transaction-mode pooler
  (Neon's `-pooler` host, PgBouncer), where sqlx's session lock could
  leak. When the role may not create tables, its error's `what` is
  `NO_CREATE_PRIVILEGE`.
- The merge queue runs its checks (`.aura/queue-check.sh`), and the
  harness's too, as the harness depends on it.
