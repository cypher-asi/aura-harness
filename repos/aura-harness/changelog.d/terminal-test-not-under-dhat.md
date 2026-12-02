### Tests with every feature on no longer hang running a command in a terminal

##### Fixed

- `command_with_width_runs_in_a_terminal` is skipped with `--features
  dhat-heap`, which `cargo test --all-features` turns on. dhat is then the
  allocator of aura-app's whole test binary and spin-locks every
  allocation, and the terminal's child allocates between fork and exec:
  when another test held the lock as it forked, the child spun forever,
  and about one run in three of the terminal and repo tests hung.
