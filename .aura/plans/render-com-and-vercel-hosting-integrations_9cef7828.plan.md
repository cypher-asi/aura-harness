---
name: Render.com and Vercel hosting integrations
overview: Add independently credentialed hosting tools to Aura’s Integrations panel for target discovery, deployment inspection and explicit deployment requests. Verify the contracts against local mock APIs only.
created_at: 2026-12-06T21:25:14Z
author: 86bdd670d6dcd1272ad4cb06ad584d0fb5b0096072a882f65b26f1a775ae6315
machine: local
todos:
- id: surface
  content: Define hosting tool contracts, safe HTTP boundaries and builtin registration.
  status: completed
  assignee: implement
  phase: Build
- id: render
  content: Implement Render.com service discovery, history and checked deploys with mock tests.
  status: completed
  assignee: implement
  phase: Build
- id: vercel
  content: Implement Vercel project discovery, history and scoped redeploys with mock tests.
  status: completed
  assignee: implement
  phase: Build
- id: docs
  content: Verify mutation authorization, document operator workflows and add the release note.
  status: completed
  assignee: implement
  phase: Verify
- id: ship
  content: Run relevant checks, fix regressions and ship through the merge queue.
  status: completed
  phase: Verify
---

# Render.com and Vercel hosting integrations

Add independently credentialed hosting tools to Aura’s Integrations panel for target discovery, deployment inspection and explicit deployment requests. Verify the contracts against local mock APIs only.

## Todos

- [x] Define hosting tool contracts, safe HTTP boundaries and builtin registration. (@implement)
- [x] Implement Render.com service discovery, history and checked deploys with mock tests. (@implement)
- [x] Implement Vercel project discovery, history and scoped redeploys with mock tests. (@implement)
- [x] Verify mutation authorization, document operator workflows and add the release note. (@implement)
- [x] Run relevant checks, fix regressions and ship through the merge queue.

<!-- end of generated header: edit below -->

## Integration surface
Aura already registers provider manifests in `repos/aura-harness/crates/engine/aura-engine-integrations/src/builtin/mod.rs`. Add `render-hosting` and `vercel` there, with their own sealed key slots, `RENDER_API_KEY` and `VERCEL_TOKEN` fallbacks, read-only connection tests and no credential delivery to workers. Leave the RNDR adapter and its tool names untouched.

## Target selection and authorization
Expose `list_targets`, `list_deployments` and `deploy` under each provider prefix. Return stable target IDs and names, deployment IDs, status and available revision metadata, with bounded, paginated discovery. Require the deploy caller to specify both the discovered target and environment, and validate identity and environment before posting. For Render, verify the service’s actual environment ID rather than assuming a service named staging belongs to staging. For Vercel, carry the configured team scope through lookup and deployment; support explicit preview or production redeploys from a verified deployment of that project. Do not silently substitute a default target, revision or environment.

Mark deploy tools as mutating and verify the registry’s existing caller grants and mode gates apply before network dispatch. Use fixed provider origins, bearer headers, bounded responses and sanitized failures. Never return raw provider payloads, credentials or environment variables. On an uncertain deployment outcome, direct operators to inspect history rather than retry automatically.

## Verification and operator handoff
Add mock contract tests for each provider’s methods, paths, scope, request bodies and revision mapping, plus negative cases for wrong targets, environments, unauthorized callers and sensitive error bodies. Update `docs/integrations.md` in the harness project with credential setup, least-privilege guidance, exact tool arguments and provider-specific limitations. Add a changelog fragment, run format, crate tests and Clippy, then submit the change to the merge queue. No live deployment is part of verification.
