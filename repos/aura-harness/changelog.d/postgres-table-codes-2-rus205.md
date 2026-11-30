### Postgres Phase 5: stores merge without touching each other's lines

##### Changed

- Every list a Phase 5 store adds to (`aura-store-shadow`'s
  `domains/mod.rs`, `tests/it/main.rs` and `Cargo.toml`, and `aura-app`'s
  `db_shadow::domains`) keeps a commented slot per store, sorted by
  code: a store adds its lines under its own slot and changes no other
  line. The crate root re-exports the domains whole, so it needs no line
  per store.
- `docs/postgres-migration.md` section 7.1 lists every store, one entry
  each with a blank line between, and `docs/configuration.md` points
  there instead of listing the stores twice.
