### The invariant check passes on main again

##### Fixed

- `scripts/check_invariants.sh` passes again. It failed on a `Command::new("sh")` in the merge queue runner's nextest install, `hub/queue_runner/tools.rs`. That call was in tests written inline in the file, which the check reads as runtime code, so the tests now live in `hub/queue_runner/tools/tests.rs`, as `docs/invariants.md` asks. The hub installs cargo-nextest on the runner the same way as before.
