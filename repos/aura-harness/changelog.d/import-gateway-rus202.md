### aura-router moves into the repo as aura-gateway

##### Added

- `gateway/` holds aura-gateway, the model proxy and billing service
  that was cypher-asi/aura-router, with its whole history. It is its own
  Cargo workspace, with its own changelog in `gateway/CHANGELOG.md`;
  `cargo test --manifest-path gateway/Cargo.toml --workspace` runs its
  tests, and the merge queue runs them for changes under `gateway/`.
