### Shadow mode runs in the terminal and desktop app

##### Added

- With `AURA_DB_MODE=shadow`, a `DATABASE_URL` and a zOS sign-in, the
  terminal and desktop app copy every agent's record to Postgres in the
  background, every five seconds. They still write and read only the
  local store. A missing URL or sign-in, or a database that's down,
  is logged once and leaves the app as it is in `off`; setup is retried
  every minute. `aura -p` doesn't run it.
