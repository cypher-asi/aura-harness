---
name: Verify deployed hub lifecycle
overview: Continue the existing §13 verification without starting another activation or changing existing machines.
created_at: 2026-12-13T04:26:58Z
updated_at: 2026-12-13T04:38:23Z
author: 115b7f24affaec8666aa63524b314fcc24a0d1d7ea04134917ac48aad7fab070
model: chatgpt/gpt-6.3-astra
machine: aura-rus920-115b
todos:
- id: access
  content: Confirm the deployed revision and private holder visibility.
  status: pending
- id: verify
  content: Run one isolated lifecycle check only when safe and verify cleanup.
  status: pending
---

# Verify deployed hub lifecycle

Continue the existing §13 verification without starting another activation or changing existing machines.

## Todos

- [ ] Confirm the deployed revision and private holder visibility.
- [ ] Run one isolated lifecycle check only when safe and verify cleanup.

<!-- end of generated header: edit below -->

## Deployment evidence
PR #1044 merged as `77707b665`. The aura-api Vercel check succeeded and production readiness returned 200. Neither proves which private machines the deployed key can read. The status route in `repos/aura-api/crates/aura-api/src/routes/cloud_hub.rs` reads hub state, not provider visibility.

## Provider check
Ask the desktop owner to confirm in boxd that the integration account lists the current private build provider or queue runner. No credentials are needed in chat. Compare that result with any existing post-deploy activation error. In `repos/aura-api/crates/aura-api/src/cloud_hubs/admit.rs`, a missing machine differs from permission denial; a demand for a shared holder indicates old code.

## Disposable verification
Only proceed with an isolated account and a verified teardown path. Follow `repos/aura-harness/docs/aura-in-the-cloud.md` §13, testing isolation, sleep/wake and return to local independently of coordinator placement. Remove only the test resources. No source changes are required.
