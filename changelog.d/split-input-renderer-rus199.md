### Input renderer split under the size limit

##### Changed

- Internal: the input box's drawing moved from `renderer/input/mod.rs`
  into `renderer/input/draw.rs`, bringing the file under 500 lines. The
  load summary test no longer trips Clippy's `needless_range_loop`, and
  `aura-store-db`'s re-exports are in rustfmt's order again. Nothing
  behaves differently.
