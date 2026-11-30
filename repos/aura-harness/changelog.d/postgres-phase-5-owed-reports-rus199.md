### The owed reports' copy in Postgres (Phase 5)

##### Added

- The reports agents owe (the `owed` list of `inbox-owed.json`, a row
  per report, keyed by agent and message id) are copied to Postgres,
  sealed, in every mode that syncs, and `aura db verify` reports them as
  the `owed reports` store. Primary starts only when they verify too. The
  rest of the saved inbox waits for Phase 6. The default stays `off`;
  nothing is copied down and no local file is changed.
