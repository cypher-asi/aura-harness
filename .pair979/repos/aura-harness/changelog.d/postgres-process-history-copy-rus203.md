### The process history and approval rules' copy in Postgres (Phase 5)

##### Added

- The Processes tab's history (`process_history.json`) and the "always
  allow" approval rules (`approvals.json`) are copied to Postgres, sealed,
  in every mode that syncs, and `aura db verify` reports them as the
  `process history and approvals` store. Primary starts only when they
  verify too. A file that can't be read fails the pass and leaves the copy
  as it was. The default stays `off`; nothing is copied down or deleted
  locally.
