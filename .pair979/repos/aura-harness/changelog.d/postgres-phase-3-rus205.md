### Checking the Postgres copy against the local store

##### Added

- `aura db verify [--dir <data dir>]` compares the copy shadow mode
  made of every agent's record with the local store, entry by entry down
  to the opened body, and prints one line per agent (match; behind, not
  synced yet; mismatch at entry N; ahead; only in Postgres) and a
  summary. It exits non-zero on anything but a match or a copy behind.
  It needs a zOS sign-in, writes nothing anywhere, and may run while the
  app does: the local store is opened as a RocksDB secondary. A store
  that isn't encrypted yet, is part way through it, or has no key is
  refused, never prepared.
