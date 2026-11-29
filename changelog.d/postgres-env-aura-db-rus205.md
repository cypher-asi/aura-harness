### A place for the Postgres connection, and `aura db check`

##### Added

- `DATABASE_URL` connects aura to its Postgres database, the canonical
  one on PlanetScale (`docs/postgres-migration.md`). Put it in
  `~/.aura/.env` (`chmod 600`) or the repo's `.env`; `.env.example` shows
  the PlanetScale and local forms. Nothing is stored there yet.
- `aura db check` connects, runs `SELECT version()` and prints the
  server's version and how long it took. With no `DATABASE_URL`, it says
  where to put one. The connection string's user and password are never
  printed or logged.
- `scripts/dev-postgres/compose.yaml` starts a local Postgres 17 for
  development, on `127.0.0.1:5432`.
- Pool limits and timeouts: `AURA_DB_MAX_CONNECTIONS`,
  `AURA_DB_MIN_CONNECTIONS`, `AURA_DB_CONNECT_TIMEOUT_SECS`,
  `AURA_DB_ACQUIRE_TIMEOUT_SECS`, `AURA_DB_IDLE_TIMEOUT_SECS` and
  `AURA_DB_STATEMENT_TIMEOUT_MS` (`docs/configuration.md`).
