### The repo makes room for the gateway

##### Changed

- The merge queue now runs the checks of the project an entry changes:
  the harness's `cargo build`/`cargo test --workspace` for changes
  outside `gateway/`, the gateway's for changes inside it, and both when
  it can't tell (`.aura/merge-queue.toml`, `scripts/queue-check.sh`).
- `gateway/` is excluded from the root Cargo workspace and from the
  harness's invariant and file size checks, ready for the model proxy
  to move in as the gateway (`docs/monorepo.md`). There is no gateway yet,
  so nothing the harness runs changes.
