### The read mode

##### Added

- `DbMode::Read`, parsed from `AURA_DB_MODE=read`: shadow's copy, and
  record reads from it. `DbMode::syncs` and `DbMode::reads` say what a
  mode does. A refused value now names `off, shadow or read`.
