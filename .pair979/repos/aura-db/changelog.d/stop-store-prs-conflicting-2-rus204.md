### Keyed rows: a store declares its own tables

##### Changed

- `Table` is a value, `Table::new(code, name)`, that each store declares
  in its own module, instead of an enum every store's PR edited. The codes
  given out are `aura_db::ASSIGNED` (`src/codes.rs`), one line per table,
  merged by union so stores added in parallel don't conflict. Its tests
  keep codes and names unique, positive and snake case, and keep every
  code that had landed where it is.
