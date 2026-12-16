### Rust 1.91 is the harness's minimum version

##### Changed

- The harness workspace's minimum Rust version is 1.91.0. It was 1.88.0,
  but its dependencies had moved past that: `notify-types` 2.3.1 (under
  `notify`, which the notes store uses to watch files) needs 1.91 and
  `rusqlite` 0.43 (the notes import) needs 1.89, so CI's
  `cargo check (MSRV 1.88.0)` job failed on main. The MSRV job now
  checks with `cargo +1.91.0`. 1.91 is the highest `rust-version` any
  crate in `Cargo.lock` declares, so it is the lowest version the whole
  tree builds on. Raising it was chosen over pinning the two crates
  back: rusqlite would need an older major version, and the pin would
  have to be held against every later `cargo update`.
