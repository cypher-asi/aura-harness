### The plan for the `repos/` layout

##### Changed

- `docs/monorepo.md` plans the move to a top level of `repos/aura-harness/`,
  `repos/aura-gateway/` and `repos/aura-db/` beside company-wide `docs/`:
  what moves where, what stays at the root, one Cargo workspace per
  project, everything that assumes the harness at the root and its fix,
  how history is kept, the cut-over with the queue held, and the
  decisions it needs. Nothing has moved yet.
