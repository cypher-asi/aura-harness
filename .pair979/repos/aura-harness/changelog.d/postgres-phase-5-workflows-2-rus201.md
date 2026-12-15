### The workflows' copy in Postgres (Phase 5)

##### Added

- Workflows (with their versions, schedules and webhooks), their runs and
  the runs' events are copied to Postgres, sealed, in every mode that
  syncs, and `aura db verify` reports them as the `workflows` store.
  Primary starts only when they verify too. A run sends only its changed
  summary and new events. The default stays `off`; nothing is copied down
  and nothing local is changed.
