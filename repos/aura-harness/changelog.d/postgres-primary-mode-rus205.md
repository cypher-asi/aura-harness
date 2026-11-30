### Postgres as the record's truth (AURA_DB_MODE=primary)

##### Added

- `AURA_DB_MODE=primary` in the terminal and desktop app: once this run's
  comparison of every agent's record with Postgres comes back clean (the
  rule `aura db verify` exits 0 on), Postgres is the record's truth and
  the local store its write-ahead buffer. If the comparison fails the app
  warns and stays in `read`. The default stays `off`.
- In primary, an agent another device writes, or that Postgres is ahead
  on or disagrees with, is read-only on this device: its commits are
  refused and its new turns don't start, with the reason in the chat.
- While the database is offline, commits wait locally and the header
  shows "Database offline, N changes waiting to sync"; at 50,000 waiting,
  new turns don't start until it is back. A running turn is never cut off.

##### Changed

- Every mode that syncs keeps its writer id in `<data dir>/.aura-db-writer`,
  so a restarted app takes back its own agents' leases at once.
