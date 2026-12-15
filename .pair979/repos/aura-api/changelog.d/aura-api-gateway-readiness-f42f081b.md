### aura-api checks ZID sign-ins with zauth itself

aura-api no longer asks aura-gateway who a token belongs to. It accepts zauth (ZID) access tokens and checks them itself: locally against zauth's published Ed25519 keys, then with zauth's introspection, so sign-in works without any gateway.

##### Changed

- A bearer token must be a zauth access token: an EdDSA JWT signed by a key from `https://zauth.zero.tech/.well-known/jwks.json`, with issuer `https://zid.zero.tech` and audience `zero-vault`, current. aura-api then asks zauth's `POST /v1/auth/introspect` (with the caller's own token, no secret) and accepts only an active session for the same identity. The user is the token's `sub`, the ZID identity id. Accepted tokens are still cached for `AURA_API_AUTH_CACHE_SECS` (60 s).
- New settings, none secret: `ZAUTH_URL` (default `https://zauth.zero.tech`), `ZAUTH_ISSUER`, `ZAUTH_AUDIENCE`, `ZAUTH_TIMEOUT_SECS` (10 s) and `ZAUTH_JWKS_CACHE_SECS` (600 s). `AURA_GATEWAY_URL` and `AURA_GATEWAY_TIMEOUT_SECS` are gone.
- `GET /health/ready` checks only the database: `{"status","database","uploads"}`, where `uploads` says whether a Blob store is configured without calling it. The gateway check is gone.

##### Fixed

- Sign-in, `/v1/me`, the device relay and uploads answered 503 `AUTH_UNAVAILABLE` on every deployment, because no reachable gateway served `GET /v1/auth/me`.
