### Repository destination tests pass the invariant check

##### Fixed

- The merge queue's repository destination tests moved from
  `forge/destination.rs` into `forge/destination/tests.rs`. Their `git`
  fixture calls now sit in a test file, so `main` passes invariant §1
  again. Behavior is unchanged.
