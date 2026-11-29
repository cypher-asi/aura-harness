# aura-db

The Postgres data layer: its crates, schema, `sqlx` migrations and local
dev setup. A project of its own in the mono-repo (`docs/monorepo.md`,
section 10.7), with its own Cargo workspace and `Cargo.lock`; the move to
`repos/aura-db/` is a plain `git mv`.

- It depends on no harness crate and not on `workspace-hack`: the harness
  depends on it, by path.
- It builds and tests with no running Postgres (`SQLX_OFFLINE=true` with
  the committed `.sqlx/` data); tests that need a database run only when
  `DATABASE_URL` is set.
- The merge queue runs its checks (`scripts/queue-check.sh`) once
  `aura-db/Cargo.toml` exists, and the harness's too once the harness
  depends on it.
