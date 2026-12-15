### The invariant check passes on main again

##### Fixed

- `scripts/check_invariants.sh` passes again. It used to fail on two `Command::new("sh")` calls in the merge queue runner's boot code. Both were in tests written inline in `queue_runner/boot.rs`, which the check reads as runtime code, so the tests now live in `queue_runner/boot/tests.rs`. Boot does the same thing on the runner as before, and `docs/invariants.md` now says where such tests go.
