### File checkpoint metadata's copy in Postgres (Phase 5)

##### Added

- Each turn's file checkpoint manifest (`checkpoints/<agent>/turns/<ms>.json`)
  is copied to Postgres, sealed, as a row keyed by agent and turn start, in
  every mode that syncs, and `aura db verify` reports them as the
  `file checkpoints` store. Primary starts only when they verify too. The
  copies of edited files (`checkpoints/<agent>/blobs/`) stay files. The
  default stays `off`; nothing is copied down and no local file is changed.
