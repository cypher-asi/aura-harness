### The repo's projects live under `repos/`

##### Changed

- The harness moved into `repos/aura-harness/`, the gateway into
  `repos/aura-gateway/` and aura-db into `repos/aura-db/`, each its own
  Cargo workspace; the company-wide docs stay in `docs/`, with a new
  top-level `README.md` and `docs/README.md`. Files moved without
  changes, so `git log --follow` and `blame` follow them. Run `cargo` in
  a project's folder: there is no workspace at the top.
- The merge queue's check is `.aura/queue-check.sh`, run for each project
  an entry changes. `git_ship`, `aura changelog` and the agents' ship
  rule find each project's `changelog.d/` under `repos/`, the size check
  covers every project from the top, and a cloud project snapshot of a
  repo like this one builds each of its Cargo workspaces.
