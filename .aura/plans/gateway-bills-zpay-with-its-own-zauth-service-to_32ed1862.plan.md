---
name: Gateway bills zpay with its own zauth service token
overview: aura-gateway signs in to zauth with its machine key (audience zpay), caches that token, and sends it as the Bearer on zpay's /v1/usage/check and /v1/usage, replacing the user's token on those calls.
created_at: 2026-12-13T03:40:55Z
author: 419e1d44428c47894eae054f89941ca56928e6f717e72dd79ea5aaf5b4cfda57
model: claude/claude-opus-5-5
machine: aura-rus914-419e
todos:
- id: zauth-module
  content: Add zid dep and the proxy `zauth` module (challenge, signer, ServiceToken cache)
  status: pending
- id: zpay-client
  content: Switch billing::Zpay to the service token with 401 retry; update client tests
  status: pending
- id: server-wiring
  content: Wire settings into AppState, replace zpay_for in handlers, update handler tests
  status: pending
- id: script-docs
  content: Port setup-aura-gateway-token.sh, document env vars, changelog
  status: pending
- id: checks-ship
  content: fmt, clippy, test, file-size check; git_ship
  status: pending
---

# Gateway bills zpay with its own zauth service token

aura-gateway signs in to zauth with its machine key (audience zpay), caches that token, and sends it as the Bearer on zpay's /v1/usage/check and /v1/usage, replacing the user's token on those calls.

## Todos

- [ ] Add zid dep and the proxy `zauth` module (challenge, signer, ServiceToken cache)
- [ ] Switch billing::Zpay to the service token with 401 retry; update client tests
- [ ] Wire settings into AppState, replace zpay_for in handlers, update handler tests
- [ ] Port setup-aura-gateway-token.sh, document env vars, changelog
- [ ] fmt, clippy, test, file-size check; git_ship

<!-- end of generated header: edit below -->

## Finding that changes the brief

zauth has no `client_credentials` grant on `/v1/oauth/token`. Its docs (`docs/integration/service-clients.md`) explain why: machine keys are ML-DSA-87 and JOSE has no algorithm for them. A service gets its token from `GET /v1/auth/challenge`, then `POST /v1/auth/login/machine` with `audience: "zpay"`, and renews it with `POST /v1/auth/refresh`. The reference commit 9e18f67 implements exactly that flow, so this port follows it.

## Design

- New module `aura-gateway-proxy::zauth` (directory module, files under 500 lines): the challenge decoding and 130-byte canonical form, `ZidMachineSigner` (zid at the rev zauth pins, `fb62b6e`), and `ServiceToken`, one shared in-memory token that is renewed 60 s before expiry (refresh first, then a new login), never handed out with 30 s or less left, and kept while zauth is down if it still has time left.
- `billing::Zpay` holds the HTTP client, zpay's URL and a `ServiceToken` instead of a user token. It is built once in `AppState` (`state.zpay`). `zpay_for(&token)` and the user-token path to the usage endpoints are removed. `user_id` stays in each body, so the user still decides whose account is checked and billed.
- zpay's answers on usage calls: 401 drops the token, signs in again and retries once; a second 401, a 403 (zpay doesn't allow the gateway's identity) or a 503 is `BILLING_UNAVAILABLE` (503), so pre-checks still fail closed.
- The `/v1/billing/*` pass-through routes (`/v1/accounts/me` and so on) keep the caller's own token: they read the user's own account, which only the user's token can name.

## Settings

- `ZPAY_URL` (default `https://zpay.zero.tech`), `ZAUTH_URL` (already read for sign-in, default `https://zauth.zero.tech`), `ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID`, `ZAUTH_MACHINE_KEY` (secret, never logged or echoed), and an optional `ZAUTH_MACHINE_KEY_EPOCH` (default 0).
- The audience is fixed at `zpay`. `ZAUTH_AUDIENCE` already means the audience of users' tokens in this gateway, so the zauth script's advice to set `ZAUTH_AUDIENCE=zpay` must not be followed here; the docs say so.
- The gateway still starts with no settings. With none of the three machine settings, paid calls answer `BILLING_UNAVAILABLE` and startup logs an error. Setting only some of them, or a malformed UUID or key, is a startup error that names the setting.

## Script and docs

- `repos/aura-gateway/scripts/setup-aura-gateway-token.sh`, ported from zauth's. It runs zauth's `zid-client` from a zauth checkout (`ZAUTH_REPO`, else a clone of the public repo) and ends by printing the gateway's Vercel variables.
- The settings go into `README.md` next to the gateway's other settings, `docs/api.md` (Billing) is updated, and a changelog entry is added.

## Tests

- Canonical challenge bytes match zauth's, and the zid signature verifies under the machine-challenge context.
- Against a stub zauth plus zpay: the token goes out as the Bearer on check and debit with nothing else, the token is cached across calls and concurrent callers, refresh near expiry, fallback to login, the stale-token window, a retry on 401, no retry on 403 or 503, zauth down, and a token for the wrong audience.
- The settings parser: complete, missing, partial and malformed settings, and the key is never echoed.
