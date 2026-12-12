---
name: zpay accepts users' zauth tokens
overview: Let zpay's usage and user routes accept a user's own zauth token (audience zero-vault), scoped to that user's account, with a bounded grace window for late debits; record the aura-api token decision.
created_at: 2026-12-12T20:36:51Z
author: 9895017c99ae2cae62609d638c4552a00ed71b9ba39bb9d087c4fac15ce688de
model: claude/claude-opus-5-5
machine: aura-eng213-9895
todos:
- id: verifier
  content: Add user-token verification (audience, issuers, grace, cache) to zero_sign_in.rs
  status: pending
- id: extractors
  content: Add UsageCaller extractor, own-account checks in usage handlers, AuthUser EdDSA branch
  status: pending
- id: tests
  content: Integration tests for scoping, mismatch, audience, late debit, user routes
  status: pending
- id: docs
  content: 'Docs: configuration.md decisions (grace window, aura-api tokens), README'
  status: pending
- id: ship
  content: Run ci-check, push branch, open PR on cypher-asi/zpay
  status: pending
---

# zpay accepts users' zauth tokens

Let zpay's usage and user routes accept a user's own zauth token (audience zero-vault), scoped to that user's account, with a bounded grace window for late debits; record the aura-api token decision.

## Todos

- [ ] Add user-token verification (audience, issuers, grace, cache) to zero_sign_in.rs
- [ ] Add UsageCaller extractor, own-account checks in usage handlers, AuthUser EdDSA branch
- [ ] Integration tests for scoping, mismatch, audience, late debit, user routes
- [ ] Docs: configuration.md decisions (grace window, aura-api tokens), README
- [ ] Run ci-check, push branch, open PR on cypher-asi/zpay

<!-- end of generated header: edit below -->

## Where the work happens
In `cypher-asi/zpay` (cloned to `/tmp/zpay`), branch `aura/zpay-accepts-users-zauth-tokens-eng213`, PR to `main`. aura-harness is not edited.

## Design
- `ZeroSignIn` gains a user-token verifier: same EdDSA/JWKS/claim-shape checks, but `aud` must contain `zero-vault` (`settings.user_audience`), `iss` must be zpay's configured issuer or one of `settings.user_issuers` (`https://zid.zero.tech`; both are only ever signed by zauth's keys from zauth's JWKS). Introspection is required, with positive answers cached up to 60 s in a cache separate from the service one.
- Service and operator tokens are unchanged: `z-billing`, never `zero-vault`.
- New extractor `UsageCaller` for `/v1/usage/check` and `POST /v1/usage`: a service caller (unchanged) or a user. A user may act only on its own account: a body `user_id` that differs from the token `sub` is 403. Batch, quote and credit grants stay service-only.
- Late debit: on `POST /v1/usage` only, a user token up to 900 s past `exp` is accepted with offline checks only (signature, issuer, audience, lifetime, own account). Debits are already idempotent on `event_id`. Recorded in docs with the reasoning.
- `AuthUser` (accounts, credits, subscriptions, payments) accepts EdDSA zauth user tokens through the same verifier, before the existing RS256/HS256 paths.
- aura-api gateway tokens: not accepted by zpay (audience `aura-gateway`, a second trust root outside zauth revocation). Decision and the gateway/aura-api follow-up are recorded in `docs/configuration.md`.

## Tests
Integration tests in `crates/z-billing-service/tests/user_tokens.rs`: own-account check and debit, user_id mismatch 403, zero-vault accepted only on user paths (operator/service grants still refuse it), wrong issuer/audience refused, late debit within grace accepted and beyond grace refused, late token refused on check, user routes reachable with a user token.

## Checks
`bash scripts/ci-check.sh build test` (plus postgres if available), clippy on the service crate.
