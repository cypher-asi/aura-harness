### The merge queue runs clippy, and the toolchain is pinned

##### Changed

- The merge queue's check (`.aura/queue-check.sh`) runs `cargo clippy
  --all-targets ... -- -D warnings` for each project an entry changes,
  after rustfmt and before the build, so lint errors no longer land on
  `main`. The harness lints the crates it checks; the gateway, aura-db,
  zui and z-billing lint their workspace with their build's flags. A
  warning fails the entry with the fix as its last line;
  `AURA_QUEUE_CLIPPY=0` skips it. See `docs/merge-queue-runner.md`,
  "Lints next".
- `rust-toolchain.toml` pins Rust 1.100.1 instead of `stable`, so new
  lints arrive only with a deliberate bump, which the queue checks in
  every project.
- The CI workflow templates in `.github/ci-workflows/` install the pinned
  toolchain, check the MSRV with `cargo +1.88.0`, run the harness's CI
  when zui changes, and gain `zui.yml`. They take effect once installed
  with `bash scripts/install-ci-workflows.sh`.
