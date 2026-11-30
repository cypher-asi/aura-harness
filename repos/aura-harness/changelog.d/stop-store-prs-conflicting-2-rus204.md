### Postgres stores no longer conflict with each other

##### Changed

- Each Phase 5 store declares its tables, codes and registration in its
  own module under `aura-store-shadow`'s `domains/stores/`
  (`Table::new(code, name)` and a `STORE`), and `aura-app` opens every
  store listed there, in code order. The only lists a new store adds to,
  the codes (`aura-db`'s `codes.rs`), the store and test modules and
  `docs/postgres-stores.md`, are one line per entry and marked
  `merge=union` in a root `.gitattributes`, so two stores added in
  parallel merge cleanly in either order. Tests keep codes unique,
  matching `aura_db::ASSIGNED`, and every store opening to the domain it
  declares. How to add a store is in `docs/postgres-stores.md`.

##### Added

- The merge queue settles a conflict only in union files itself (the
  target's `.gitattributes` `merge=union` files, or `union = [...]` in
  `.aura/merge-queue.toml`), as it does `CHANGELOG.md`, then runs the
  checks; a real conflict still goes back to its owner. Its early
  conflict probe and overlap notices skip union files too.
