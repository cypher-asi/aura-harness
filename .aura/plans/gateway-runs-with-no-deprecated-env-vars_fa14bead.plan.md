---
name: Gateway runs with no deprecated env vars
overview: Remove Auth0, the cookie secret (self-signed HS256) and INTERNAL_SERVICE_TOKEN from aura-gateway, make every setting optional (provider keys included), prove the router boots from an empty environment and still takes zauth tokens, then confirm https://gateway.aura.ai/health after Vercel deploys.
created_at: 2026-12-12T20:45:03Z
author: d98cb6c2d3b5d0e68610ba9c42e09543613483dd1ebf4468374f1d224517016f
model: claude/claude-opus-5-5
machine: aura-rus895-d98c
todos:
- id: auth
  content: 'Auth crate: drop Auth0/HS256/InternalToken, TokenValidator::new(), TrustedProxies::from_value, tests'
  status: pending
- id: server
  content: 'Server: Settings source, nothing required, optional Anthropic key, key resolved before credit check, AppState cleanup'
  status: pending
- id: tests
  content: Server tests on zauth tokens via JWKS stub; empty-env boot, zauth auth, missing-key tests
  status: pending
- id: docs
  content: Docs, .env.example, README, api.md, monorepo 10.9, changelog
  status: pending
- id: ship
  content: fmt, clippy, tests, git_ship
  status: pending
- id: live
  content: Verify https://gateway.aura.ai/health after deploy
  status: pending
---

# Gateway runs with no deprecated env vars

Remove Auth0, the cookie secret (self-signed HS256) and INTERNAL_SERVICE_TOKEN from aura-gateway, make every setting optional (provider keys included), prove the router boots from an empty environment and still takes zauth tokens, then confirm https://gateway.aura.ai/health after Vercel deploys.

## Todos

- [ ] Auth crate: drop Auth0/HS256/InternalToken, TokenValidator::new(), TrustedProxies::from_value, tests
- [ ] Server: Settings source, nothing required, optional Anthropic key, key resolved before credit check, AppState cleanup
- [ ] Server tests on zauth tokens via JWKS stub; empty-env boot, zauth auth, missing-key tests
- [ ] Docs, .env.example, README, api.md, monorepo 10.9, changelog
- [ ] fmt, clippy, tests, git_ship
- [ ] Verify https://gateway.aura.ai/health after deploy

<!-- end of generated header: edit below -->

## Why it fails live

`crates/server/src/app.rs` calls `required(...)` for `AUTH0_DOMAIN`, `AUTH0_AUDIENCE`, `AUTH_COOKIE_SECRET`, `INTERNAL_SERVICE_TOKEN` and `ANTHROPIC_API_KEY`. The Vercel project has none of them, so `router_from_env` errors, `main` returns and every invocation is `FUNCTION_INVOCATION_FAILED`.

## Auth crate

- `TokenValidator` keeps only zauth and aura-api EdDSA checks. `TokenValidator::new()` takes no arguments (plus `Default`); the Auth0 RS256 path, the self-signed HS256 path (`SELF_SIGNED_KID`, the cookie secret) and `KeyKind::Rsa`/`JwksClient::auth0` go. Any other token is refused with a message naming what is accepted.
- `InternalAuth` / `InternalToken` (no route uses them) are deleted.
- `TrustedProxies::from_value(Option<&str>)` so the server can read settings from any source; `from_env` delegates.
- Tests: the HS256 test becomes "a self-signed HS256 token is refused"; zauth/aura-api tests stay.

## Server crate

- `app.rs` becomes `app/mod.rs` with a `Settings` source (process env, or a map in tests). `router_from(&Settings)` builds the router; `router_from_env` wraps it. Nothing is required; `ANTHROPIC_API_KEY` becomes `Option` like the other provider keys. `S3Config::from_lookup` lets S3 read from the same source.
- `AppState` loses `internal_token`; `anthropic_api_key: Option<String>`.
- The proxy resolves the provider key before the zpay credit check, so a provider with no key answers its clear "not configured" error without calling zpay.
- Server tests mint zauth tokens with a test Ed25519 key served by a loopback JWKS stub (`test_state` starts it) instead of HS256 cookie-secret tokens.
- New tests: the router builds from empty settings and `/health` answers 200 `ok`; a zauth token authenticates `/v1/auth/me` on a router built from settings that only point `ZAUTH_URL` at the stub; an Anthropic model call with no key is a clear 400, not a crash.

## Docs and config

`.env.example`, `README.md`, `docs/api.md` and `docs/monorepo.md` 10.9 drop the deprecated variables, state that no variable is required, and record the decisions. Changelog entry in `repos/aura-gateway/changelog.d/`.

## Decisions

- Auth0 sign-in, the cookie secret and `INTERNAL_SERVICE_TOKEN` are removed entirely; self-signed HS256 zOS tokens are no longer accepted.
- No env var is required; a provider with no key answers "<provider> provider not configured" (400, as the other providers already did).
- `AURA_NETWORK_TOKEN`, `AURA_STORAGE_TOKEN` and the `S3_*` credentials are service-key plumbing for optional features; kept as optional and reported, not deleted.
- `ZPAY_API_KEY` stays ignored with its warning.

## Verify live

After the merge queue lands it and Vercel deploys, `curl https://gateway.aura.ai/health` must answer 200; if not, find the cause (Vercel logs if reachable) and report what only the user can set.
