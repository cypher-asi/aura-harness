### Gate's learning data's copy in Postgres (Phase 5)

##### Added

- Gate's attempt log (`gate/attempts.jsonl`, a row per line) and the
  criteria written for replays (`gate/replay_criteria.json`, a row per
  entry) are copied to Postgres, sealed, in every mode that syncs, and
  `aura db verify` reports them as the `gate` store. Primary starts only
  when they verify too. The default stays `off`; nothing is copied down
  and no local file is changed.
