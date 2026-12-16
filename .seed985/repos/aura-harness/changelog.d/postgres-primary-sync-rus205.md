### The primary sync (library)

##### Added

- `aura-store-shadow` gains the sync of `AURA_DB_MODE=primary`, not
  switched on in the app yet. Each pass keeps a `SyncStatus`: whether
  Postgres answers, how many local entries wait to sync, and which agents
  this device may not write (another device holds the agent, Postgres is
  ahead of it or disagrees, or only Postgres has it). The status is the
  local store's write gate: commits to those agents are refused, and new
  turns stop when 50,000 entries are waiting. A database that doesn't
  answer makes no agent read-only. `primary_check` is the verify the mode
  starts only after.
- A sync can keep one writer id across restarts and take longer leases
  (10 minutes in primary), so a restarted app takes back its own agents
  at once.
