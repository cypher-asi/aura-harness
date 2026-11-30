### The hub's JSON files in Postgres (Phase 5, sixth store)

##### Added

- The PROCESSES history and the approval rules (`process_history.json`,
  `approvals.json` in the data dir) are copied to Postgres with the
  other stores, each file one row, sealed on the way in, in every mode
  that syncs; `aura db verify` reports them as `hub files`. Files over
  50 MB stay local only. The default stays `off`.
