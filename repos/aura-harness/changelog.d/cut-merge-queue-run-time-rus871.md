### The merge queue lints in the build instead of compiling everything twice

##### Changed

- `.aura/queue-check.sh` no longer runs `cargo clippy` as a pass of its
  own before the build. Clippy's driver is cargo's workspace wrapper
  for every build and test the check runs (`--config
  build.rustc-workspace-wrapper=...`, with `-D warnings` in
  `CLIPPY_ARGS`, as `cargo clippy -- -D warnings` sets them), so each
  project's own crates are linted in the one compile that builds them.
  The build check builds `--all-targets`, clippy's target set. Measured
  in the check jail of a 4-vCPU machine for an entry every crate builds
  on: the build check went from 473 s to 384 s and both checks from
  661 s to 570 s. The same lints still fail the entry, ending with the
  fix; before anything compiles the script proves the driver denies a
  warning, and falls back to the old separate pass when it can't
  (`docs/merge-queue-runner.md`, "Lints next"). The first run on an
  older cache builds each project's own crates once more.
