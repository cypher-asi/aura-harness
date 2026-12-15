### The integrations' copy in Postgres (Phase 5)

##### Added

- Each integration's settings (`integrations/config.json`) and its
  credential (`integrations/secrets.sealed`) are copied to Postgres in
  every mode that syncs, sealed like every other body, and `aura db verify`
  reports them as the `integrations` store. Primary starts only when they
  verify too. No credential is in a log, a report or a clear column;
  sign-in tokens stay in the OS keychain or the vault. The default stays
  `off`.
