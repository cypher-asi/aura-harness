### The memories' copy in Postgres (Phase 5)

##### Added

- Each agent's memories (`agent_memories`, the index folded from its
  record) are copied to Postgres, sealed, in every mode that syncs, and
  `aura db verify` reports them as the `memories` store. Primary starts
  only when they verify too. The default stays `off`; nothing is copied
  down and nothing local is changed.
