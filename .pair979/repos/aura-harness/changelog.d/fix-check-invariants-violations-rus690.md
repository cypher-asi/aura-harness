### Merge queue destination tests pass the invariants check

##### Fixed

- The merge queue's push-destination tests, which run `git` to build their
  fixture repositories, moved into `forge/destination/tests.rs`, so
  `scripts/check_invariants.sh` passes on main again. No behavior changed.
