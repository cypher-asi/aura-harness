### The `repos/` plan treats `aura-db` as a new project

##### Changed

- `docs/monorepo.md` plans `aura-db`, the new Postgres data layer, as a
  new project rather than an import, and lists the two places its crate
  can live until the `repos/` move and what a project of its own needs
  before its first PR ships.
