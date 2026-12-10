### The zauth token check is a crate of its own

##### Changed

- The zauth (zID) token check (EdDSA JWTs against zauth's JWKS, then
  introspection, with accepted sign-ins cached by the token's
  fingerprint) moved from `aura-api`'s `auth` module into
  `crates/aura-zauth`, which depends on no Aura crate. aura-api behaves as
  before; the harness's cloud hub will check its clients' tokens with the
  same crate.
