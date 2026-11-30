### Phase 5 stores land together

##### Added

- The channels, workflows, owed reports, integrations, file checkpoint
  metadata and traces copies land in one merge, each under its code in
  `aura_db::Table` and in its own slot of the shared lists; section 7.1
  of `docs/postgres-migration.md` lists each as copied and verified.
