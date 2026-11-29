### Faster merge queue runs

##### Changed

- The merge queue's harness check builds and tests only the crates an
  entry changes and the crates that depend on them, instead of the
  whole workspace. Changes to what every crate builds with (the root
  manifest, `Cargo.lock`, the toolchain, `scripts/` and the like) still
  check everything, and docs, changelog fragments and plans alone check
  nothing. `AURA_QUEUE_SELECT=0` turns it off.
- Queue tests run with cargo-nextest when it is installed, with doctests
  after them; `AURA_QUEUE_NEXTEST=0` goes back to `cargo test`. A failure under
  nextest still names the failing tests and shows their output, as under
  `cargo test`. A batch's checks run every test (`--no-fail-fast`) so the
  queue sees each failure when it narrows the batch down; a single
  entry's stop at the first one.
- The local merge queue builds into its own cache next to its worktree,
  as the cloud runner does, so it no longer fights over the hub's own
  target folder or loses its cache when its worktree is made again.
