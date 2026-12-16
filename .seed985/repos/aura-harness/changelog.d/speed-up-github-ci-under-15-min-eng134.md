### Faster GitHub CI

##### Changed

- CI's tests run in three `cargo nextest --partition count:N/3` shards
  side by side, and a `cargo test` job passes only when all three do.
  Together the shards run every test once; doctests run in the first.
- The test job's Rust build cache is saved even when a test fails, so a
  red main still leaves PRs a warm dependency build (cold, the build was
  22 of the job's 26 minutes).
- Every `rust-cache` in the workflows saves only on `main`; PRs restore
  main's. PR caches had filled the repo's 10 GB of Actions cache and
  evicted main's.
- `cargo deny`, `cargo audit`, `cargo machete` and `cargo hakari` install
  prebuilt binaries with `taiki-e/install-action` instead of building
  them with `cargo install`, and those jobs no longer keep a build cache.
- A new push to a PR cancels that PR's CI run on the old commit; main's
  runs are never cancelled.
