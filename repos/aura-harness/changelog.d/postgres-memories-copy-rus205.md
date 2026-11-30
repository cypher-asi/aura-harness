### The memories' copy in Postgres (Phase 5, third store)

##### Added

- Each agent's memories (the index folded from its record) are copied to
  Postgres with the other stores, in every mode that syncs, and
  `aura db verify` reports them as the `memories` store. The default
  stays `off`.
