### Reliable linking of the development build

##### Fixed

- `cargo run` and tests rebuild `aura-store-db` without incremental
  compilation, avoiding the inconsistent cached object files observed on
  Rust 1.90 that made the linker fail with `undefined hidden symbol`.
  The store keeps its runtime optimization, and other crates keep their
  incremental builds.
