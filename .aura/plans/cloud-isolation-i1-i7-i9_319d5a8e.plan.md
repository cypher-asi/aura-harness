---
name: Cloud isolation I1-I7, I9
overview: Build the isolation steps of cloud-isolation.md so hubs reach aura-api only with short-lived, DPoP-bound, user-scoped hub tokens, members talk only to their hub, and no hub holds DATABASE_URL or the user's zID token. Each step lands through the merge queue before the next starts.
created_at: 2026-12-11T23:14:10Z
author: e124b34e2c8f2de5c06d0d63f92b2ccbb00477e0064a16d9f581dcdedf052912
model: claude/claude-opus-5-5
machine: aura-rus855-e124
todos:
- id: i1
  content: 'I1: SignIn (session_id, iat) in aura-zauth; lock hubs row (fresh sign-in, session from token); RLS-bypass check + readiness report; tests; ship'
  status: pending
- id: i1b
  content: 'I1 follow-up: check prod /health/ready role_rls; enable refusal or report needs-user'
  status: pending
- id: i2
  content: 'I2: hub grants, token exchange, signing key + JWKS, DPoP, HubCaller, liveness cache, audit; aura-db codes 53-55; tests; ship'
  status: pending
- id: i3
  content: 'I3: hub Ed25519 key at activation, grant client, assertion/DPoP client, registration+heartbeat, door owner from grant; cloud hub refuses zID session'
  status: pending
- id: i4
  content: 'I4: /v1/hub/records/* in aura-api; aura-store-shadow backend over aura-api; cloud hub refuses DATABASE_URL'
  status: pending
- id: i5
  content: 'I5: members talk only to their hub (no mesh token/peer URLs, hub relays, unknown senders refused)'
  status: pending
- id: i6
  content: 'I6: node tokens 24h + role-scoped routes'
  status: pending
- id: i7
  content: 'I7: gateway-only token for members; refuse zID-billed models on cloud members until gateway accepts'
  status: pending
- id: i9
  content: 'I9: /cloud revoke-hub'
  status: pending
- id: doc
  content: Record open choices in cloud-isolation.md; line up section 7 with RUS849's P6a edit
  status: pending
---

# Cloud isolation I1-I7, I9

Build the isolation steps of cloud-isolation.md so hubs reach aura-api only with short-lived, DPoP-bound, user-scoped hub tokens, members talk only to their hub, and no hub holds DATABASE_URL or the user's zID token. Each step lands through the merge queue before the next starts.

## Todos

- [ ] I1: SignIn (session_id, iat) in aura-zauth; lock hubs row (fresh sign-in, session from token); RLS-bypass check + readiness report; tests; ship
- [ ] I1 follow-up: check prod /health/ready role_rls; enable refusal or report needs-user
- [ ] I2: hub grants, token exchange, signing key + JWKS, DPoP, HubCaller, liveness cache, audit; aura-db codes 53-55; tests; ship
- [ ] I3: hub Ed25519 key at activation, grant client, assertion/DPoP client, registration+heartbeat, door owner from grant; cloud hub refuses zID session
- [ ] I4: /v1/hub/records/* in aura-api; aura-store-shadow backend over aura-api; cloud hub refuses DATABASE_URL
- [ ] I5: members talk only to their hub (no mesh token/peer URLs, hub relays, unknown senders refused)
- [ ] I6: node tokens 24h + role-scoped routes
- [ ] I7: gateway-only token for members; refuse zID-billed models on cloud members until gateway accepts
- [ ] I9: /cloud revoke-hub
- [ ] Record open choices in cloud-isolation.md; line up section 7 with RUS849's P6a edit

<!-- end of generated header: edit below -->

## Approach

Each step is its own branch and merge-queue entry, in the doc's order. aura-api deploys to production on landing, so every aura-api change is additive: new routes answer 503 until their secret is set, and existing callers (desktops, today's hubs) keep working. Harness changes that touch hub files are coordinated with RUS849 (P6a) first.

## I1: lock the `hubs` row

- `aura-zauth` parses `session_id`, `iat` and `auth_time` into a `SignIn` (user, session, signed-in-at). `Identity` gains a `sign_in` method with a default built from `user`, so the harness's door and test identities compile unchanged.
- `Caller` carries the session and its age. `POST /v1/hub` takes `session_id` from the token, not the body. It replaces a live hub only with a sign-in under 10 minutes old. `DELETE /v1/hub` needs the same freshness.
- aura-api checks `bypasses_rls` once per process. `/health/ready` reports it (`role_rls`). Requests that reach the database are refused with 503 while the role bypasses RLS. Production's value is checked through `/health/ready` before the refusal is switched on, so a Neon role that still bypasses RLS doesn't take aura-api down. If it does bypass, this is reported to COO2 as needs-user.
- Tests: echoing another session's `session_id` gets 409; a stale sign-in can't replace or retire a live hub; a bypassing role is refused.

## I2: hub grants and hub tokens (aura-api, aura-db codes 53, 54, 55)

- `POST /v1/hub/grants` (fresh zID sign-in) stores a grant for the caller's hub: hub id, the Ed25519 public key's thumbprint, scopes, 90-day expiry. `POST /v1/hub/grants/{hub_id}/extend` and `DELETE /v1/hub/grants/{hub_id}` take any sign-in of the user.
- `POST /v1/hub/token` exchanges a hub-signed assertion for a 15-minute EdDSA hub token with `cnf.jkt`, signed with `AURA_API_HUB_SIGNING_KEY`. `/.well-known/jwks.json` publishes the public key.
- A `HubCaller` extractor checks `Authorization: DPoP` plus a DPoP proof, then grant and `hubs`-row liveness (60 s cache). User routes keep taking only `Caller`, so Notes, the relay and grants refuse a hub token by construction.
- Audit rows for grant changes and exchanges; exchange `jti`s kept for 60 s in code 54.
- Without the signing key, the new routes answer 503. The key's name and how to generate it go to COO2.

## I3: the hub signs in with its grant (harness)

- The hub's Ed25519 key is made at `--activate` (0600), next to the X25519 handoff key.
- A hub-token client handles the assertion, DPoP proofs and renewal, plus the registration heartbeat. The door's owner comes from the grant.
- A cloud hub refuses to start with a zID session on disk. Built on RUS849's P6a code where it overlaps.

## I4: the record copy through aura-api

- `/v1/hub/records/*` routes in aura-api under `hub:records`.
- A backend in `aura-store-shadow` that talks to them, so a cloud hub syncs with no `DATABASE_URL`. A cloud hub refuses `DATABASE_URL`.

## I5 to I7, I9 (harness)

- **I5.** Drop the project mesh token and peer URLs from the directory. `/v1/mesh/mail` accepts only the node token. The hub relays peer mail. Unknown sender ids are refused on both sides.
- **I6.** Node tokens carry a 24 h expiry and a role, with re-claim over `Exec`. Routes are gated by role.
- **I7.** `POST /v1/hub/gateway-token` in aura-api (`aud` the gateway, `sub` the user, the agent id, 15 min). The hub hands members that token instead of the zID token. If the gateway doesn't accept it yet, zID-billed models are refused on cloud members, and the gap is reported.
- **I9.** `/cloud revoke-hub` deletes the grant, deletes the boxd key, stops `HUB1`, and lists what the user must rotate by hand.

## Doc

Each choice the doc leaves open is recorded in `docs/cloud-isolation.md` as it is made. Section 7 is lined up with RUS849's P6a doc edit once it lands.
