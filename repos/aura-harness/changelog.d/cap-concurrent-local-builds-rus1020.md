### At most two builds at a time on your computer

##### Changed

- The desktop app runs at most two builds at once, counted across every
  agent's `cargo` commands (`build`, `check`, `clippy`, `test` and the
  like, in `run_command`), the merge queue's checks that run on your
  computer and the app's own rebuild of the cloud binary. A third build
  waits for a slot; the wait is not part of a command's timeout, and a
  build that has waited 10 minutes runs anyway. Four builds at once, each
  on half the CPUs, had frozen an 8-core computer. Set `AURA_BUILD_SLOTS`
  to another number, or to `0` for no cap (`docs/configuration.md`,
  "Builds at once").
- `scripts/build-cloud-binary.sh` and `scripts/cloud-boot-smoke.sh` take
  one of the same slots when you run them yourself.
- The app no longer rebuilds the cloud binary at startup when it was
  already built from the commit your source tree is at: the build script
  records that commit next to the binary (`aura.source`). A tree with
  uncommitted changes, or a binary a base image refused, is rebuilt as
  before.
