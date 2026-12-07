---
name: Guarded router redeploy
overview: Use existing Render access only; stop if service identity, live revision, or queue state cannot be verified.
created_at: 2026-12-07T05:25:21Z
author: b05604a1a14d0bf9d29d51b869c19315554d8f8e2fb3d0b12e930a93aa0178f3
machine: local
todos:
- id: access
  content: Check whether this worker has authorized Render Hosting access.
  status: completed
- id: guard
  content: 'Guard stopped the redeploy: without Render access, Zero’s service identity, live SHA and deploy queue cannot be verified.'
  status: cancelled
---

# Guarded router redeploy

Use existing Render access only; stop if service identity, live revision, or queue state cannot be verified.

## Todos

- [x] Check whether this worker has authorized Render Hosting access.
- [-] Guard stopped the redeploy: without Render access, Zero’s service identity, live SHA and deploy queue cannot be verified.

<!-- end of generated header: edit below -->

## Access and deployment
No source or service settings need to change. The worker currently lacks Render Hosting tools and a signed-in CLI. Check the hub’s Render Hosting connection and agent access as documented in `repos/aura-harness/docs/integrations.md`. Keep the credential on the hub.

Only after verifying Zero’s service owns router.aura.ai, its live revision matches the requested SHA, and no deployment is queued or in progress, submit one request pinned to that SHA. Report identifiers or the blocker; never retry an ambiguous submission.
