### The merge queue holds every Rust file to 500 lines

##### Changed

- The merge queue's check (`.aura/queue-check.sh`) now runs the 500-line
  file limit (`scripts/check_file_size.sh`) right after the format check,
  for the build, the test and the pre-ship check. An entry that brings a
  Rust file over 500 lines fails, and the output names each file and its
  line count. Files the target is already over on are a note, not a
  failure. Before, only CI ran the limit, so files over it could land.
  `AURA_QUEUE_SIZE=0` turns it off.
- The three files over the limit are split into modules, with no change
  in what they do: the cloud hub's saved placements move to
  `hub/saved.rs`, the merge queue runner's wire types and `RunnerApi`
  move to `runner/wire.rs` and `runner/api.rs`, and the app's recovery
  holds, wave pacing and reset reading move to `recover/state/hold.rs`,
  `wave.rs` and `reset.rs`.
