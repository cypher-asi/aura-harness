---
name: Gateway accepts live zauth tokens, then verify zpay billing live
overview: Live zauth issues `iss` https://zauth.zero.tech but aura-gateway and aura-api default to https://zid.zero.tech, so every zID sign-in is refused (401) before billing. Fix the default, ship, then rerun the live paid request with a throwaway wallet zID.
created_at: 2026-12-13T04:01:19Z
author: 885361ae13b17dffc29d918cbfeaa2185066efbc653d3de5bc344bf989dbe988
model: claude/claude-opus-5-5
machine: aura-rus916-8853
todos:
- id: fix
  content: Default ZAUTH_ISSUER to https://zauth.zero.tech in aura-gateway and aura-api, with tests and docs
  status: pending
- id: ship
  content: Run fmt/clippy/tests and git_ship
  status: pending
- id: live
  content: After deploy, rerun live sign-in + paid request, check debit, revoke sessions
  status: pending
---

# Gateway accepts live zauth tokens, then verify zpay billing live

Live zauth issues `iss` https://zauth.zero.tech but aura-gateway and aura-api default to https://zid.zero.tech, so every zID sign-in is refused (401) before billing. Fix the default, ship, then rerun the live paid request with a throwaway wallet zID.

## Todos

- [ ] Default ZAUTH_ISSUER to https://zauth.zero.tech in aura-gateway and aura-api, with tests and docs
- [ ] Run fmt/clippy/tests and git_ship
- [ ] After deploy, rerun live sign-in + paid request, check debit, revoke sessions

<!-- end of generated header: edit below -->

## What was observed

- A throwaway wallet zID (identity `39d78431-…`) signed up at zauth; its token has `iss` `https://zauth.zero.tech`, `aud` `["zero-vault"]`, kid `key_epoch_0` (zauth's JWKS).
- `GET https://gateway.aura.ai/v1/auth/me` and `/v1/billing/account` answer `401 Key ID 'key_epoch_0' not found in JWKS`: the gateway's issuer default `https://zid.zero.tech` doesn't match, so the token is checked as an aura-api token. `api.aura.ai/v1/me` refuses it too.
- So billing could not be reached; whether the three `ZAUTH_*` billing settings are present is still unknown.

## Fix

- `repos/aura-gateway/crates/auth/src/zauth/mod.rs`: `DEFAULT_ZAUTH_ISSUER` becomes `https://zauth.zero.tech`; update its default test and README, docs/api.md, .env.example.
- `repos/aura-api/crates/aura-zauth/src/lib.rs`: same default, its tests and README.
- Changelog entries in both projects' `changelog.d/`.

## Live check after the deploy

- Sign in again with the throwaway wallet, call `/v1/auth/me` (sign-in works with `ZAUTH_AUDIENCE` not `zpay`), then one small `POST /v1/messages` (max_tokens 1). 503 with the not-configured message means the settings are missing; 402 or 200 means the service token works; on 200 read `/v1/billing/transactions` for the debit.
- Revoke every session of the throwaway identity at the end.

## Decisions

- Change the default rather than accept two issuers: zauth issues one issuer, and the env var still overrides it.
