# Dependency security repair — 2026-12-08

Baseline: `cf7a33d2c` (main, after the cargo-deny argument fix).
The installed `ci.yml` and `security.yml` check the harness workspace;
its path dependencies also include aura-db. Each project's separate
lockfile was checked here, including aura-gateway and aura-db.

## Baseline findings

The following cargo-deny failures were reproduced with 0.20.2 and the
RustSec database fetched on 2026-12-08. That version checked unmaintained
transitive dependencies by default; 0.22.3 defaults to workspace scope.
The policy now explicitly checks all scopes so upgrades cannot silently
relax this gate. Repeated versions of one affected crate are grouped.

| Advisory | Crate | Workspaces | Finding |
| --- | --- | --- | --- |
| [RUSTSEC-2024-0436](https://rustsec.org/advisories/RUSTSEC-2024-0436.html) | `paste` | aura-gateway, aura-harness | paste - no longer maintained |
| [RUSTSEC-2024-0449](https://rustsec.org/advisories/RUSTSEC-2024-0449.html) | `unsafe-libyaml` | aura-harness | unsafe-libyaml is unmaintained |
| [RUSTSEC-2025-0141](https://rustsec.org/advisories/RUSTSEC-2025-0141.html) | `bincode` | aura-harness | Bincode is unmaintained |
| [RUSTSEC-2026-0049](https://rustsec.org/advisories/RUSTSEC-2026-0049.html) | `rustls-webpki` | aura-gateway | CRLs not considered authoritative by Distribution Point due to faulty matching logic |
| [RUSTSEC-2026-0098](https://rustsec.org/advisories/RUSTSEC-2026-0098.html) | `rustls-webpki` | aura-gateway | Name constraints for URI names were incorrectly accepted |
| [RUSTSEC-2026-0099](https://rustsec.org/advisories/RUSTSEC-2026-0099.html) | `rustls-webpki` | aura-gateway | Name constraints were accepted for certificates asserting a wildcard name |
| [RUSTSEC-2026-0104](https://rustsec.org/advisories/RUSTSEC-2026-0104.html) | `rustls-webpki` | aura-gateway | Reachable panic in certificate revocation list parsing |
| [RUSTSEC-2026-0105](https://rustsec.org/advisories/RUSTSEC-2026-0105.html) | `core2` | aura-gateway | core2 is unmaintained, all versions yanked |
| [RUSTSEC-2026-0190](https://rustsec.org/advisories/RUSTSEC-2026-0190.html) | `anyhow` | aura-gateway | Unsoundness in `Error::downcast_mut()` |
| [RUSTSEC-2026-0192](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) | `ttf-parser` | aura-harness | `ttf-parser` is unmaintained |
| [RUSTSEC-2026-0204](https://rustsec.org/advisories/RUSTSEC-2026-0204.html) | `crossbeam-epoch` | aura-gateway | Invalid pointer dereference in `fmt::Pointer` impl for `Atomic` and `Shared` when the underlying pointer is invalid |
| [RUSTSEC-2026-0258](https://rustsec.org/advisories/RUSTSEC-2026-0258.html) | `h2` | aura-gateway | h2 unbounded empty DATA frames |
| [RUSTSEC-2026-0285](https://rustsec.org/advisories/RUSTSEC-2026-0285.html) | `rustls` | aura-gateway | TLS 1.3 handshake messages incorrectly accepted across encryption level boundaries |
| [RUSTSEC-2026-0346](https://rustsec.org/advisories/RUSTSEC-2026-0346.html) | `rustls` | aura-gateway | `Debug` impls for client session values expose TLS secrets |
| [RUSTSEC-2026-0348](https://rustsec.org/advisories/RUSTSEC-2026-0348.html) | `rustls` | aura-gateway | Brotli certificate decompression can allocate up to 1 GiB before authentication |
| [RUSTSEC-2026-0349](https://rustsec.org/advisories/RUSTSEC-2026-0349.html) | `rustls` | aura-gateway | Unauthenticated ServerHello can downgrade later connections to classical key exchange |
| [RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) | `zvariant` | aura-harness | `zvariant` is unmaintained |
| [RUSTSEC-2026-0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) | `zbus_names` | aura-harness | `zbus_names` is unmaintained |
| [RUSTSEC-2026-0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) | `zvariant_derive` | aura-harness | `zvariant_derive` is unmaintained |
| [RUSTSEC-2026-0382](https://rustsec.org/advisories/RUSTSEC-2026-0382.html) | `rustls-webpki` | aura-gateway | Certificate verification may accept distrusted intermediates |
| [RUSTSEC-2026-0386](https://rustsec.org/advisories/RUSTSEC-2026-0386.html) | `tokio` | aura-db, aura-gateway, aura-harness | `AsyncFd::new` and related constructors violate I/O safety |
| [RUSTSEC-2026-0387](https://rustsec.org/advisories/RUSTSEC-2026-0387.html) | `crypto-bigint` | aura-gateway | Multiple timing variability issues in operations intended to be constant-time |
| [RUSTSEC-2026-0391](https://rustsec.org/advisories/RUSTSEC-2026-0391.html) | `zstd` | aura-harness | Data from an abandoned stream leaks into the next stream on a reused context |
| [RUSTSEC-2026-0398](https://rustsec.org/advisories/RUSTSEC-2026-0398.html) | `zstd-safe` | aura-harness | `Seekable::decompress` sets a `Vec` length beyond its capacity for offsets past the end |
| [RUSTSEC-2026-0403](https://rustsec.org/advisories/RUSTSEC-2026-0403.html) | `zstd-safe` | aura-harness | Uninitialized memory exposed when streaming decompression of a legacy frame fails |
| [RUSTSEC-2026-0410](https://rustsec.org/advisories/RUSTSEC-2026-0410.html) | `zstd-sys` | aura-harness | WebAssembly allocator shim corrupts memory on allocation failure |
| [RUSTSEC-2026-0441](https://rustsec.org/advisories/RUSTSEC-2026-0441.html) | `pin-utils` | aura-db, aura-gateway, aura-harness | `pin-utils` is unmaintained |
| [RUSTSEC-2026-0463](https://rustsec.org/advisories/RUSTSEC-2026-0463.html) | `openssl` | aura-gateway | Out-of-bounds write in `aes::unwrap_key` |
| [RUSTSEC-2026-0473](https://rustsec.org/advisories/RUSTSEC-2026-0473.html) | `openssl` | aura-gateway | Buffer overflow in `Deriver::derive` and `PkeyCtxRef::derive` with OpenSSL 1.1.x |
| [RUSTSEC-2026-0474](https://rustsec.org/advisories/RUSTSEC-2026-0474.html) | `openssl` | aura-gateway | `X509Ref::ocsp_responders` can produce a `&str` that is not valid UTF-8 |
| [RUSTSEC-2026-0475](https://rustsec.org/advisories/RUSTSEC-2026-0475.html) | `openssl` | aura-gateway | Buffer overflow in `MdCtxRef::digest_final` |
| [RUSTSEC-2026-0476](https://rustsec.org/advisories/RUSTSEC-2026-0476.html) | `openssl` | aura-gateway | Buffer overflow with AES key wrap with padding in `cipher_update` |
| [RUSTSEC-2026-0477](https://rustsec.org/advisories/RUSTSEC-2026-0477.html) | `openssl` | aura-gateway | Buffer overflow with AES key wrap with padding in `cipher_update_inplace` |
| [RUSTSEC-2026-0478](https://rustsec.org/advisories/RUSTSEC-2026-0478.html) | `openssl` | aura-gateway | Unchecked callback lengths in PSK and cookie callbacks |
| [RUSTSEC-2026-0479](https://rustsec.org/advisories/RUSTSEC-2026-0479.html) | `openssl` | aura-gateway | Out-of-bounds read when a PEM password callback returns an oversized length |
| [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html) | `rustix` | aura-harness | xattr functions mark unwritten bytes as initialized when given a zero-length buffer |
| [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) | `chrono` | aura-gateway, aura-harness | chrono is unmaintained |
| [RUSTSEC-2026-0555](https://rustsec.org/advisories/RUSTSEC-2026-0555.html) | `chrono-tz` | aura-harness | chrono-tz is unmaintained |
| [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592.html) | `url` | aura-db, aura-gateway, aura-harness | Stack overflow in `Url::origin()` on nested `blob:` URLs |
| [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html) | `serde_json` | aura-db, aura-gateway, aura-harness | Deserializing RawValue from Map skips JSON validation |
| [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) | `serde_json` | aura-db, aura-gateway, aura-harness | Parsing Value from untrusted input can overflow stack |
| [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html) | `serde_json` | aura-db, aura-gateway, aura-harness | Deserialization of `bool` in a map key can produce non-UTF-8 error message |

Cargo-audit 0.23.0 additionally failed on these lockfile-only dependencies:

| Advisory | Crate | Workspaces | Finding |
| --- | --- | --- | --- |
| [RUSTSEC-2023-0071](https://rustsec.org/advisories/RUSTSEC-2023-0071.html) | `rsa` | aura-db, aura-harness | Marvin Attack: potential key recovery through timing sidechannels |
| [RUSTSEC-2026-0418](https://rustsec.org/advisories/RUSTSEC-2026-0418.html) | `libz-sys` | aura-harness | libz-sys build script leaks environment variables in the build directory |
| [RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) | `libsqlite3-sys` | aura-db, aura-harness | `libsqlite3-sys` via C SQLite CVE-2026-119375 |

Baseline cargo-audit vulnerability counts (including multiple versions):
harness 11, database 6, gateway 32. Its informational warnings also included
unsound lru/rand/rustix/zstd-safe versions and yanked pin-project-lite; those
were updated, along with the vulnerabilities above.

License failures: harness `webpki-roots` 0.26.11 and 1.0.12 required
CDLA-Permissive-2.0, absent from the allow-list. Native-root TLS removes
those dependency paths. All four internal gateway packages lacked license
metadata and were treated as publishable; they are now explicitly private
(`publish = false`), matching their service-only use and the existing policy.

Ban failure: gateway `openssl-sys` 0.9.112, brought in by reqwest's
default native-tls backend. Selecting rustls with system roots removes it.

Machete failures: harness `aura-ui-terminal/base64` and
`aura-engine-workflows/tracing`; gateway `aura-gateway-auth/{serde_json,tracing}`,
`aura-gateway-core/{serde,tracing}` and `aura-gateway-server/futures-util`.
All were unused and removed; no machete suppressions were added.

## Repair

Reuse RUS712's dependency-only commits from #884, preserving authorship:
`c277f7770` and `a8e3107f2`. They update vulnerable dependencies, replace
the abandoned chrono/chrono-tz and cron paths, upgrade the portal picker,
use native TLS roots, and isolate the Postgres driver so the SQLx facade
does not retain unused vulnerable MySQL dependencies in the lockfile.

Refresh aura-db's independent lockfile for serde_json, tokio, url and
futures-util. Refresh the gateway graph, use jsonwebtoken's AWS-LC backend,
remove the legacy S3 TLS client, preserve SigV4a on its patched crypto backend, and raise its declared minimum to Rust 1.94.1 for the patched AWS SDK
(the repository already builds with Rust 1.100.1). Upgrade portable-pty
to 0.9 and the harness HTTP/futures dependencies, removing serial and
pin-utils and allowing the old serial advisory exception to be deleted.

Only specific unmaintained advisories without a compatible upgrade remain
excepted in deny.toml: bincode through syntect, paste through metal/rav1e,
ttf-parser through the font stack, and unsafe-libyaml through serde_yaml.
Each exception is limited to the exact upstream dependents and expires on
2027-03-01. Ratatui and AWS SDK updates also remove the unsound lru versions.
The terminal and desktop use Ratatui 0.30.2's `CellDiffOption` API in place
of deprecated cell skip fields. Scrollbar hit-testing follows Ratatui's
fixed thumb length and clamped position; the existing exhaustive render/drag
comparison verifies it.
No vulnerability or license exception was added. Cargo-audit still reports maintenance notices; notably `croner`
locks its optional chrono backend even with only the jiff backend enabled.
`cargo tree --all-features --target all -i chrono` confirms chrono is absent
from the active graph. These informational notices do not fail cargo-audit.

## Reproduce

From each project directory under `repos/`:

```sh
cargo deny --config ../aura-harness/deny.toml check
cargo audit
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Use cargo-deny 0.22.3 or newer for dependent-scoped, expiring exceptions.
Use cargo-machete 0.10 or newer. In aura-harness run
`cargo machete --skip workspace-hack`; in aura-db and aura-gateway run
`cargo machete` because those workspaces have no workspace-hack directory
and `--skip workspace-hack` rejects a nonexistent path.

The harness uses Hakari: run `cargo hakari generate && cargo hakari manage-deps`,
then `cargo hakari generate --diff`, `cargo hakari manage-deps --dry-run` and
`cargo hakari verify`. Both Hakari commands were also attempted in aura-db
and aura-gateway; neither workspace has a Hakari configuration or generated
workspace-hack crate.

Local UI golden tests expect UTC and short temporary paths, as on CI.
Use `TZ=UTC TMPDIR=/var/tmp cargo test --workspace` on hosts with another
timezone or a long Cargo-configured temporary directory.
