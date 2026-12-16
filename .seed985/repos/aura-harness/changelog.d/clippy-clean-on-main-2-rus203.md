### The workspace passes Clippy with warnings denied again

##### Fixed

- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
  passes again in `repos/aura-harness`. Before, it failed on three lints
  in test code: `map_unwrap_or` in `tests/it/config_boundary.rs` and an
  unneeded closure in `bool::then` in two `aura-ui-terminal` renderer
  tests. Behaviour is unchanged.
