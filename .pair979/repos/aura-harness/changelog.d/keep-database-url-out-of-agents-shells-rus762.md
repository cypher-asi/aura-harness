### Database connection strings stay out of agents' shells

##### Security

- `DATABASE_URL`, any `*_DATABASE_URL` and the `AURA_DB_*_URL` variables
  (`AURA_DB_TEST_URL`, `AURA_DB_TEST_ADMIN_URL`) are no longer exported
  to aura's process environment. Before, the `.env` loader put
  `DATABASE_URL`, with its password, there, and every command the
  harness started inherited it: agents' shells, tool runs and the user's
  terminal. aura-config now holds them in memory (`env_file::var`) and
  takes those the app started with out of its environment, as it already
  does for `BLOB_READ_WRITE_TOKEN`. The other `AURA_DB_*` settings are
  unchanged.
- The Postgres sync (`AURA_DB_MODE`) and `aura db` read the held values.
  The desktop supervisor's child and a Restart get them too, so a
  `DATABASE_URL` exported in the shell that started aura still reaches
  the app.
- A test runs `env` from an app that loaded a `.env`, over pipes and in
  a terminal, and finds no connection string.
