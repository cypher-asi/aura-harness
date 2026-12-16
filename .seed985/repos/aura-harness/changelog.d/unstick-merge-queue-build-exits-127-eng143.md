### The merge queue builds again on a runner without the policy tools

##### Fixed

- `.aura/queue-check.sh`'s dependency policy installs a missing
  cargo-machete, cargo-deny or cargo-hakari itself, prebuilt through
  cargo-binstall (fetched first when cargo lacks it) into cargo's own
  `bin`, in a few seconds, as the hub does when it makes or wakes the
  runner. The runner had none of them, so since the policy check landed
  every build that changed a manifest or `Cargo.lock`, and every run on
  main itself, exited 127 and the queue stopped landing. A tool that
  still can't be installed now skips the policy with a warning instead
  of holding the queue; GitHub CI's deny, machete and hakari jobs still
  check every PR. `AURA_QUEUE_INSTALL=0` turns the install off.
