### Keyed rows: one list of table codes

##### Added

- Every Phase 5 store's `Table` variant, with its code: memories 6,
  channels 7-9, workflows 10-12, owed reports 15, integrations 16-17,
  sessions 20-21, file checkpoints 22, traces 23-24, cloud state 25-27,
  beside the codes already on main (1-5, 13-14, 18-19, 40-41). `rows.rs`
  is now the one place a code is assigned, and a test pins the list.
