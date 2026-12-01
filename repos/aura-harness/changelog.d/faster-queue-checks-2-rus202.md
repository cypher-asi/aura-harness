### Queue checks take less time

##### Changed

- The merge queue's build check now builds the tests too, in the same
  cargo run as the libraries and binaries, so their compile overlaps
  instead of following; the test check then only runs them. A test that
  doesn't compile now fails the build check. On a 4-core machine a large
  entry (22 crates) went from 5.5 to 4.3 minutes, a small one barely
  changed.
- A change to aura-db checks only the harness crates that depend on it
  (aura-store-shadow, aura-app, aura-cli, aura-desktop and the root
  package), not the whole harness.
