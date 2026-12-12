---
name: Gateway bills zpay with the user's own zauth token
overview: aura-gateway accepts the user's zauth (zID) access token and sends that same token to zpay for credit checks and usage debits, so it holds no zpay key; ZPAY_API_KEY and every z-billing trace leave the gateway's code, config and docs.
created_at: 2026-12-12T20:15:14Z
author: d23b7c2a505c0ff4f85bddd79ecbce0b52cfd9294bd7fda65c09f3c88d2128d7
model: claude/claude-opus-5-5
machine: aura-rus888-d23b
todos:
- id: auth-zauth
  content: Accept zauth access tokens in aura-gateway-auth (zauth module, issuer routing, config, tests)
  status: pending
- id: user-token
  content: Carry the caller's bearer in AuthUser as a redacted UserToken
  status: pending
- id: zpay-client
  content: billing::Zpay handle sending the user's token; drop x-api-key/x-service-name; 401/403 -> Forbidden; stub-zpay tests
  status: pending
- id: server-wiring
  content: Remove ZPAY_API_KEY from state/config, add ZAUTH_* config, update all billing call sites and handler tests
  status: pending
- id: docs
  content: README, docs/api.md, .env.example, docs/monorepo.md 10.9/10.7b, harness README, changelog entries
  status: pending
- id: checks
  content: fmt, clippy, tests for the gateway; live zpay/zauth probe
  status: pending
- id: ship
  content: git_ship and report env vars + zpay hand-off to COO2
  status: pending
---

# Gateway bills zpay with the user's own zauth token

aura-gateway accepts the user's zauth (zID) access token and sends that same token to zpay for credit checks and usage debits, so it holds no zpay key; ZPAY_API_KEY and every z-billing trace leave the gateway's code, config and docs.

## Todos

- [ ] Accept zauth access tokens in aura-gateway-auth (zauth module, issuer routing, config, tests)
- [ ] Carry the caller's bearer in AuthUser as a redacted UserToken
- [ ] billing::Zpay handle sending the user's token; drop x-api-key/x-service-name; 401/403 -> Forbidden; stub-zpay tests
- [ ] Remove ZPAY_API_KEY from state/config, add ZAUTH_* config, update all billing call sites and handler tests
- [ ] README, docs/api.md, .env.example, docs/monorepo.md 10.9/10.7b, harness README, changelog entries
- [ ] fmt, clippy, tests for the gateway; live zpay/zauth probe
- [ ] git_ship and report env vars + zpay hand-off to COO2

<!-- end of generated header: edit below -->

## Where things stand

- The gateway already talks to zpay (`ZPAY_URL`, default `https://zpay.zero.tech`), but with a service key: `ZPAY_API_KEY` sent as `x-api-key` plus `x-service-name: aura-router`, and the gateway refuses to start without it. No z-billing code is left in the gateway; `repos/z-billing` is already gone from the repo (removed 2026-12-11), so nothing is left to leave alone.
- The harness signs in with zID through zauth and sends that zauth access token (EdDSA, `iss` `https://zid.zero.tech`, `aud` `zero-vault`, keys at `https://zauth.zero.tech/.well-known/jwks.json`) to the gateway, which refuses it today: it takes Auth0 RS256, zOS HS256 and aura-api gateway tokens only.
- zpay (cypher-asi/zpay, live at commit ba4d8ff) lets only service callers (a zauth service identity, still a placeholder) reach `/v1/usage*`, and its user routes refuse `zero-vault` tokens. So live zpay refuses a user's token on the usage routes until zpay changes; that change is in zpay's repo, outside this workspace.
- The live gateway answers `/health` with Vercel's `FUNCTION_INVOCATION_FAILED`, consistent with a required variable (such as `ZPAY_API_KEY`) missing.

## What changes in the gateway

- **zauth tokens accepted.** A new `crates/auth/src/zauth/` checks zauth access tokens like the aura-api path does: EdDSA, a key id in zauth's key set (cached, refetched for an unknown id), `iss` and `aud` as configured, `exp` current, a non-empty `sub`, which becomes the billed user. An EdDSA token goes to the zauth check when its (unverified) `iss` is zauth's issuer, else to the aura-api check; each check still verifies the issuer itself. No introspection in the gateway: zpay introspects when it bills, and zauth limits each IP to 100 calls a minute.
- **The user's token goes to zpay.** `AuthUser` carries the caller's bearer as a `UserToken` (Debug redacted). Billing calls go through a `billing::Zpay` handle (client, URL, the user's token): `Authorization: Bearer <user token>`, no `x-api-key`, no `x-service-name`. Request bodies stay as they are (`user_id` included) so zpay can check it against the token's subject.
- **zpay refusing the token** on the credit check (401 or 403) answers 403 `FORBIDDEN` ("zpay refused this sign-in for billing"), not 401, so clients don't treat it as an expired sign-in; zpay down or other errors stay 503 `BILLING_UNAVAILABLE`. Model calls stay fail-closed.
- **Config.** `ZPAY_API_KEY` is gone from code and `AppState`; if it is still set, a startup warning says it is ignored. New optional `ZAUTH_URL` (default `https://zauth.zero.tech`), `ZAUTH_ISSUER` (default `https://zid.zero.tech`) and `ZAUTH_AUDIENCE` (default `zero-vault`), the same names and defaults aura-api uses.

## Docs

- `repos/aura-gateway/README.md`, `docs/api.md` and `.env.example`: zauth tokens accepted, billing with the user's token, the env table without `ZPAY_API_KEY` and with the `ZAUTH_*` ones.
- `docs/monorepo.md` 10.9 (Vercel env list and the "No database" bullet) and 10.7b (drop `ZPAY_API_KEY`).
- `repos/aura-harness/README.md`, "What refuses the zID token": the gateway now takes it; billing still waits on zpay accepting user tokens.
- Changelog entries in `repos/aura-gateway/changelog.d/` (and `repos/aura-harness/changelog.d/` for the README line, if the queue's changelog check wants one).

## Tests

- Auth: a zauth token is accepted with `sub` as the user; wrong audience, wrong issuer, expired, unknown key and an empty `sub` are refused; aura-api gateway tokens still pass with zauth configured.
- Billing client against a stub zpay on `127.0.0.1:0`: the check and both debits carry `Authorization: Bearer <user token>` and no `x-api-key`; a 401/403 from zpay on the check is `Forbidden`, a 500 or unreachable zpay is `BillingError`.
- Existing handler tests updated for the new state.

## Live check

- No user zauth token is reachable from this cloud machine (members hold no zID token). The check against live zpay: health, zauth's key set, and the shape of zpay's refusal on `/v1/usage/check` with no token and with a forged token. The report says exactly what blocks a real-token check: a real user zauth token, and zpay accepting user tokens on `/v1/usage*`.

## Decisions

- The gateway forwards whatever bearer the user sent; zpay decides whom it bills. Auth0, zOS and aura-api gateway tokens are forwarded too and will be refused by zpay unless zpay accepts them (cloud members on aura-api gateway tokens included; flagged in the report).
- The usage debit runs after the answer finishes with the same token. A zauth token lives 15 minutes and a Vercel request up to 800 s, so a debit can meet an expired token; it is logged with its `event_id`. Asking zpay to take a recently expired user token for `POST /v1/usage` (or an idempotent retry) is part of the zpay hand-off.
- The zpay side (user zauth tokens, `aud` `zero-vault` or a zpay audience, on `/v1/usage/check`, `/v1/usage` and the `/v1/accounts|credits|subscriptions|payments` user routes, account = token `sub`) is handed to COO2 to assign in zpay's repo; it is not changed here.
