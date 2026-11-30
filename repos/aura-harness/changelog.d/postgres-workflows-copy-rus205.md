### The workflows' copy in Postgres (Phase 5, fifth store)

##### Added

- Workflows, their runs and their run events are copied to Postgres with
  the other stores, in every mode that syncs, and `aura db verify`
  reports them as the `workflows` store. The default stays `off`.
