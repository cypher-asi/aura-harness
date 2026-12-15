### The proxy crate's large files split into modules

##### Changed

- `stream.rs`, `anthropic_compat.rs`, `billing.rs`, `providers.rs`,
  `image_gen.rs` and `google_compat.rs` in `aura-gateway-proxy` are
  module folders now, one file per part (each provider's stream, rate
  cards and estimates, request controls, validation) and their tests in
  files of their own. Code only moved, with every public path re-exported:
  no behaviour change, and the same 161 tests pass. No `.rs` file in the
  gateway is over 500 lines any more.
