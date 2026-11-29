### Rust 1.88 for the whole workspace, and clippy clean on Rust 1.99

##### Changed

- The minimum Rust version is 1.88 for every crate. It was 1.85, and
  the CI check on it left out `aura-desktop`, whose wgpu 27 needs 1.88,
  so nothing checked the build most people run. The check now builds
  the whole workspace on 1.88, and `aura` again without its `desktop`
  feature.

##### Fixed

- `cargo clippy --workspace --all-targets -- -D warnings` passes on
  Rust 1.99 as well as 1.90. On 1.99 it failed: async-trait 0.1.89
  marked the methods it generates `#[must_use]`, which clippy reported
  on every async trait method (0.1.92 no longer does), a lint the
  workspace turned on no longer exists, and it reported functions that
  had grown too long and errors too large to return. Those errors are
  boxed now, and the long functions split.
