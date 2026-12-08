### CI's tests finish again, and a hung test fails in minutes

##### Fixed

- `cargo test --all-features` no longer hangs in aura-app's terminal
  tests. With every feature on, dhat was the allocator of aura-app's whole
  test binary, and a pseudo-terminal's child allocates between fork and
  exec, so it spun forever on dhat's lock whenever another test held it.
  About 70 tests open a terminal, and CI's `cargo test` hung on every PR
  for GitHub's 6 hours from 2026-12-06 on. Since the merge queue waits for
  a PR's GitHub checks before it lands, it stopped landing (#884, #889).
  Now `load-mimalloc` wins when both allocator features are on: the tests
  run on mimalloc, the allocator the `aura` binary ships with. dhat
  profiles with `--features dhat-heap` alone, as before.

##### Added

- Every test has a hard limit. `cargo nextest` (the queue's checks)
  kills a test after 10 minutes (`.config/nextest.toml`).
- The CI workflow templates in `.github/ci-workflows/` give every job a
  `timeout-minutes` and run CI's tests with nextest. They take effect once
  installed with `bash scripts/install-ci-workflows.sh`.
