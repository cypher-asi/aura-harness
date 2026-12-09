---
name: Keep DATABASE_URL out of agents' shells
overview: Hold database connection strings in aura-config's memory instead of the process environment, so no command the harness starts inherits them, while db_shadow and `aura db` read them from aura-config.
created_at: 2026-12-09T05:30:55Z
author: ac71a6d642ae7dbf4d1e6f97157365e6d7a01b8f727da03ca522845bb5c91773
model: claude/claude-opus-5-5
machine: aura-rus762-ac71
todos:
- id: config
  content: 'aura-config: database.rs held map, routing in load, var(), restart_env(), unit tests'
  status: pending
- id: callers
  content: db_shadow and aura db read through env_file::var; supervisor child and relaunch get restart_env()
  status: pending
- id: spawn-test
  content: 'aura-exec-tools test: spawned command (pipes and pty) can''t see DATABASE_URL'
  status: pending
- id: docs
  content: Docs (configuration.md, env_file module docs) and changelog entry
  status: pending
- id: gates
  content: fmt, clippy, tests, file-size check; ship
  status: pending
---

# Keep DATABASE_URL out of agents' shells

Hold database connection strings in aura-config's memory instead of the process environment, so no command the harness starts inherits them, while db_shadow and `aura db` read them from aura-config.

## Todos

- [ ] aura-config: database.rs held map, routing in load, var(), restart_env(), unit tests
- [ ] db_shadow and aura db read through env_file::var; supervisor child and relaunch get restart_env()
- [ ] aura-exec-tools test: spawned command (pipes and pty) can't see DATABASE_URL
- [ ] Docs (configuration.md, env_file module docs) and changelog entry
- [ ] fmt, clippy, tests, file-size check; ship

<!-- end of generated header: edit below -->

## Finding

`aura_config::env_file::load` copies every `.env` variable into the process environment with `set_var`, except `BLOB_READ_WRITE_TOKEN`. Every command the harness starts (`cmd_spawn`, the PTY runner, the user terminal's first shell, merge-queue checks) inherits that environment, minus only the supervisor variables. So `DATABASE_URL` from `.env` or from the shell that started aura reaches every agent's shell.

## Change

- New module `env_file/database.rs` in aura-config. It defines `is_database_secret(name)`: `DATABASE_URL`, any name ending in `_DATABASE_URL`, and any `AURA_DB_*_URL` (`AURA_DB_TEST_URL`, `AURA_DB_TEST_ADMIN_URL`). The pool limits and `AURA_DB_MODE` are not secrets and stay exported.
- At `load`/`reload`, such variables are moved out of the process environment into an in-memory map, and `.env` values for them go to that map instead of `set_var`. Precedence is the same as before: process, nearest `.env`, `AURA_HOME/.env`, and the first value wins.
- `env_file::var(name)` returns a held secret, or else the process variable. `db_shadow` and `aura db` build `DbConfig::from_lookup(env_file::var)` instead of `DbConfig::from_env()`.
- `env_file::restart_env()` returns the held secrets (and the blob token) for commands that start the app itself again: the desktop supervisor's child and Restart's relaunch. Without it, a `DATABASE_URL` exported in the user's shell would be lost to the supervised app.

## Tests

- Unit tests in aura-config cover the name rule, routing a `.env` file's secret to the held map, and the process value winning over a file.
- An aura-exec-tools test runs its own test binary again with `DATABASE_URL` in the environment and a `.env` holding `AURA_DB_TEST_ADMIN_URL`. The inner test calls `load()`, then runs `env` through `cmd_run` (over pipes) and through the PTY. It asserts that no secret name reaches the child and that `env_file::var` still returns the values.

## Decisions

- `PGPASSWORD` and other libpq variables are left alone, because sqlx may read them from the process. Only URL variables are held.
- The live Postgres tests read `AURA_DB_TEST_URL` from the process, so they no longer get it from the app's `.env` when an agent runs them. That is the intended effect: the queue's checks set their own URL.
