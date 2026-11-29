### The server's request handlers split into modules

##### Changed

- `handlers/proxy.rs` (2,660 lines), `handlers/image_gen.rs` and
  `handlers/generate_3d.rs` are module folders now, one file per part
  (non-streaming and streaming calls, request controls, upstream errors,
  post-request billing) and their tests in a `tests/` folder of their
  own. Code only moved: no behaviour change, the same 161 tests pass.

##### Fixed

- The auth crate no longer lists `uuid`, which it never used.
