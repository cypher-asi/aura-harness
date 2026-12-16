### The agent settings' copy in Postgres (Phase 5, second store)

##### Added

- The runtime capability ledgers and the tool permission defaults are
  copied to Postgres with the registry, in every mode that syncs, and
  `aura db verify` reports them as the `settings` store. Primary starts
  only when they verify too. The default stays `off`.
