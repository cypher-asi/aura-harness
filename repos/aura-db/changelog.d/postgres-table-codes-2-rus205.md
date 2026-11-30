### Keyed rows: lists without counts

##### Changed

- `Table::ALL` is a slice, not an array with a length, so a new table
  adds one line and changes none. Each list of tables says it is one per
  line, sorted by code.
