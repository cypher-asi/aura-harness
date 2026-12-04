### The merge queue checks a changed aura-db changelog fragment

##### Fixed

- An entry that changes only aura-db's `changelog.d/` or `CHANGELOG.md`
  now runs the changelog fragment check, and only that. Before, the
  queue took those files for aura-db code. It ran aura-db's whole suite
  with a throwaway Postgres, which has no fragment test, and checked the
  fragment only through the harness crates that use aura-db.
