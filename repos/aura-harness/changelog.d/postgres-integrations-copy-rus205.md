### The integrations in Postgres (Phase 5, eighth store)

##### Added

- The integrations' settings and their keys (`integrations/config.json`,
  `integrations/secrets.sealed`, sealed locally already and sealed again)
  are copied to Postgres with the other stores; `aura db verify` reports
  them as `integrations`. The default stays `off`.
