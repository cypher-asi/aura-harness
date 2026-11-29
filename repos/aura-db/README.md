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
- The merge queue runs its checks (`.aura/queue-check.sh`), and the
  harness's too, as the harness depends on it.
