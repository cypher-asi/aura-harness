---
name: Cloud isolation design doc
overview: 'Write repos/aura-harness/docs/cloud-isolation.md: trust zones, credentials, reachability, compromise analysis, today-vs-design gaps with file refs, and ordered P-steps, including the user''s new rule that hubs hold no service key to aura-api/db.'
created_at: 2026-12-11T23:01:29Z
author: 1a2ef48739e4bc83596f3d37b9f7927e23968be079f406ab9b08a13d2afa25c0
model: claude/claude-opus-5-5
machine: aura-rus850-1a2e
todos:
- id: research
  content: 'Research code: mesh, machine_env, aura-api auth/hub routes, db_shadow, runner, builds'
  status: pending
- id: write
  content: Write repos/aura-harness/docs/cloud-isolation.md with zones, matrix, decisions, gaps, P-steps
  status: pending
- id: ship
  content: Add changelog.d entry and git_ship
  status: pending
---

# Cloud isolation design doc

Write repos/aura-harness/docs/cloud-isolation.md: trust zones, credentials, reachability, compromise analysis, today-vs-design gaps with file refs, and ordered P-steps, including the user's new rule that hubs hold no service key to aura-api/db.

## Todos

- [ ] Research code: mesh, machine_env, aura-api auth/hub routes, db_shadow, runner, builds
- [ ] Write repos/aura-harness/docs/cloud-isolation.md with zones, matrix, decisions, gaps, P-steps
- [ ] Add changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## What the doc answers

The doc lays out how aura-api/db, each hub (with its coordinator), each member machine, the build provider and the merge queue runner are separated. It is checked against the code on main, not against the plan.

## Key decisions to record

- The unit is one hub per user per org, matching the existing `hubs` row (keyed_rows code 52). There is no hub per channel. Channels within a hub are kept apart by the mesh, not by separate machines.
- No hub holds a service key to aura-api or the database (the user's rule). Each hub calls aura-api with a hub token issued to that user. aura-api issues it through a token exchange: it is bound to the hub id and the hub's own key pair (DPoP-style proof), limited to hub routes, valid for 15 minutes and revocable. The hub keeps no zID refresh token, so no per-hub zauth machine key is needed.
- The hub's Postgres copy (`db_shadow`, which uses a shared `DATABASE_URL` today) moves behind aura-api routes scoped to that user.
- Members get no aura-api token. Today the user's full zID access token reaches members as `auth_jwt`; it is replaced by a token that works only at the gateway.
- Mesh tokens are made per agent; node tokens get short lives and a narrower scope.
- The queue runner runs checks in the build jail.

## Doc only

The only file is the new doc plus a changelog entry. `aura-in-the-cloud.md` is not touched.
