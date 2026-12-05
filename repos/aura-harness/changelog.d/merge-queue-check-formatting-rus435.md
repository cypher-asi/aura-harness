### The merge queue checks formatting first

##### Changed

- `.aura/queue-check.sh` runs `cargo fmt --all -- --check` in
  `repos/aura-harness` before it builds or tests anything, in the build,
  test and pre-ship checks. A misformatted file the entry brings fails it
  in seconds. The failure ends with the files and the fix (`cargo fmt
  --all`). Misformatted files the target already has are only noted.
  Without rustfmt the check exits 127, which the queue holds on as its
  runner's trouble. `AURA_QUEUE_FMT=0` skips it. Clippy stays out of the
  queue (`docs/merge-queue-runner.md`, "Formatting first").
