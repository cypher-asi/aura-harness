### The registry's copy in Postgres (Phase 5, first store)

##### Added

- In every mode that syncs (`shadow`, `read`, `primary`), the agents,
  projects and registry settings are copied to Postgres every 30
  seconds, sealed, with only changed rows sent and rows deleted locally
  deleted from the copy. Each data directory keeps its own copy. The
  first pass of a run opens every copied row and sends again any that
  isn't the local one.
- `aura db verify` adds a line per store (match, behind, or bad rows)
  and a summary, and fails on a bad row. `AURA_DB_MODE=primary` starts
  only when the stores verify too. The default stays `off`.

##### Fixed

- The registry can be read from a store opened as a RocksDB secondary
  (`AgentStore::load_latest`), so `aura db verify` can read it while the
  app runs.
