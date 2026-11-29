### The merge queue runs aura-db's live tests against a real Postgres

##### Added

- A test check of `aura-db`, or of a crate that depends on it directly
  (or of the `aura-db/` project), gets a throwaway `postgres:17` of its
  own, started with Docker or podman where the queue runs
  (`scripts/queue-postgres.sh`) and removed when the check ends.
  `AURA_DB_TEST_URL` names its database `aura_test` as the role
  `aura_test`, which makes each test's schema and roles but is no
  superuser and has no BYPASSRLS, so row-level security applies to the
  roles it makes; `AURA_DB_TEST_ADMIN_URL` is the superuser, for setup. Each
  check has its own container, so batched entries never share a
  database, and `DATABASE_URL` is cleared so no test reaches another one.
- Without Docker or podman the live tests skip and the entry's result
  says so (`postgres: no Docker or podman here; aura-db's live tests
  skipped`); the check passes. Builds start no database. A check's
  `queue-check: note:` lines now show in the entry's result.
- The cloud queue runner installs Docker on its machine when it has no
  container engine.
