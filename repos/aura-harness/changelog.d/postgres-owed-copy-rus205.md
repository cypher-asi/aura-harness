### The inbox's saved state in Postgres (Phase 5, seventh store)

##### Added

- The owed reports and queued inbox work (`inbox-owed.json`) are copied
  to Postgres with the other stores, sealed, each pass taking the latest;
  `aura db verify` reports them as `owed reports`. The default stays
  `off`.
