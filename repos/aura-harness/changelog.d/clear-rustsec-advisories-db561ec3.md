### RustSec advisories cleared

##### Security

- `owned_ttf_parser` moves from 0.25.1, which was yanked, to 0.25.3, and
  `ab_glyph` from 0.2.32 to 0.2.33.
- The `ttf-parser` unmaintained notice (RUSTSEC-2026-0192) is ignored
  for `workspace-hack` too, not only for `fontdb` and `owned_ttf_parser`.
- RUSTSEC-2026-0387 (`crypto-bigint` 0.5.5) and RUSTSEC-2026-0620
  (`curve25519-dalek` 4.1.3, AVX-512 backend) are ignored until
  2027-03-01 in `deny.toml` and `.cargo/audit.toml`. Each ignore records
  why the bug can't be reached: zauth's OPAQUE suite does all its math
  on Ristretto255, and the AVX-512 code only compiles on nightly while
  every build uses the pinned stable toolchain. Both fixes are only
  reachable through the opaque-ke 5 pre-release.
