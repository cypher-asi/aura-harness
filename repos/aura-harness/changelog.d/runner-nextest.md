### The merge queue runner runs its tests with cargo-nextest

##### Changed

- Each time the hub makes or wakes a merge queue runner's machine, it
  installs cargo-nextest there unless it is installed already. The
  queue's checks run the tests with it, in parallel across test
  binaries and with `.config/nextest.toml`'s time limits, instead of
  with `cargo test`, one test binary at a time.
