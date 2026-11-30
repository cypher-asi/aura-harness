### Phase 5 stores land together

##### Changed

- The channels, workflows, owed reports, integrations, file checkpoint
  metadata and traces copies land in one merge, each under its code in
  `aura_db::Table`. The stores the sync copies besides the record are
  listed, and synced, in the order of their tables' codes; the docs list
  every store copied so far.
