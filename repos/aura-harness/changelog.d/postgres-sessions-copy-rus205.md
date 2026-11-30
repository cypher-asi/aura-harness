### The sessions in Postgres (Phase 5, ninth store)

##### Added

- Each agent's session checkpoints and chat notes (`sessions/`) are
  copied to Postgres with the other stores, sealed; `aura db verify`
  reports them as `sessions`. A pass reads only the files whose size or
  time changed since the last. Files over 50 MB stay local only. The
  default stays `off`.
