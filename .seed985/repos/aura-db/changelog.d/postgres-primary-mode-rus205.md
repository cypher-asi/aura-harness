### The primary mode

##### Added

- `DbMode::Primary`, parsed from `AURA_DB_MODE=primary`: Postgres is the
  record's truth and the local store its write-ahead buffer. It syncs and
  reads as `read` does; `DbMode::is_primary` says which it is, and
  `DbMode::name` spells a mode as the variable does. A refused value now
  names `off, shadow, read or primary`.
