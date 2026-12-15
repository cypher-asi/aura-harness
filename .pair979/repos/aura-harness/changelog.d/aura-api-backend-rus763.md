### The merge queue, CI and the changelog tooling know aura-api

##### Added

- `repos/aura-api`, the backend Aura API, is a project of the repo. The
  merge queue's check (`.aura/queue-check.sh`) checks a change there with
  `cargo fmt --check`, `cargo clippy ... -- -D warnings` and aura-api's
  own build or test, under `SQLX_OFFLINE=true`, skipped while
  `repos/aura-api/Cargo.toml` doesn't exist. Its `changelog.d/` and
  `CHANGELOG.md` run the fragment check alone.
- `aura changelog --project aura-api` works on aura-api's changelog, and
  `aura changelog --check` checks its fragments with the rest.
- `.github/ci-workflows/aura-api.yml` runs fmt, clippy with `-D warnings`
  and the tests in `repos/aura-api` when it or aura-db changes.
  CODEOWNERS names `/repos/aura-api/`.

##### Changed

- A change to aura-db's code also checks aura-api, which uses aura-db by
  path; so does every change that runs every project's check (the queue's
  config and scripts, the toolchain pin).
- `docs/postgres-migration.md` names aura-api as the hosted data service
  that opens the database to outside orgs (2.5, D12).
