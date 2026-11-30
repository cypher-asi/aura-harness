### The traces' copy in Postgres (Phase 5, store 11)

##### Added

- Run traces (`trace_runs`, `trace_steps`, `trace_index`) are copied to
  Postgres, sealed, in every mode that syncs, and `aura db verify`
  reports them as the `traces` store; primary starts only when they
  verify too. The default stays `off`.
- A trace's record row that is exactly what its kernel record entry
  derives to is copied as a reference to that entry, not a second copy
  (D6); any other row is copied in full.
- Runs that started more than 90 days ago leave the copy (D6). Nothing is
  deleted locally and nothing is copied down.
