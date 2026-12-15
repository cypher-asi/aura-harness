### Main's clippy and file-size checks pass again

##### Fixed

- `cargo clippy --workspace --all-targets -- -D warnings` is clean
  again: building a turn's preamble (member status, open todos and the
  channel digest) is a step of its own, `turn_preamble`, so the app's
  `turn_task` is under the 50-line limit.
- `scripts/check_file_size.sh` passes again: the command tools' `wait.rs`
  is a module, with capped pipe reading in `wait/pipes.rs` and killing a
  process group in `wait/group.rs`. Behaviour is unchanged.
