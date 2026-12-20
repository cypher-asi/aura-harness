---
name: Switch managed inference routes in place
overview: Keep allocation, node credentials and workspace intact. Require authenticated reservation checks, conditional Boxd attachment replacement and node route refresh before dispatch.
created_at: 2026-12-20T22:35:57Z
author: 86de5438d20609f9275768116b82631b66ab600d83c9b90c76aef5aeb3964d2e
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-15
todos:
- id: cas
  content: Add conditional provider changes and authorization.
  status: pending
- id: refresh
  content: Refresh node model routes without changing the claim.
  status: pending
- id: hub
  content: Request fresh model authorization and preserve recovery.
  status: pending
- id: tests
  content: Test, lint and ship.
  status: pending
---

# Switch managed inference routes in place

Keep allocation, node credentials and workspace intact. Require authenticated reservation checks, conditional Boxd attachment replacement and node route refresh before dispatch.

## Todos

- [ ] Add conditional provider changes and authorization.
- [ ] Refresh node model routes without changing the claim.
- [ ] Request fresh model authorization and preserve recovery.
- [ ] Test, lint and ship.

<!-- end of generated header: edit below -->

## Decisions
Use an explicit route change with an expected revision. Preserve allocation identity and reject stale grants. Wake sleeping members independently of plan compatibility. Never authorize a model from a cached publication or silently bill a fallback. Only private placeholders reach nodes. Fail closed if the provider or installed node cannot confirm the transition.
## Verification
Exercise isolated provider, node and authenticated route fixtures, including stale, denied and sleeping cases. Document component rollout and leave live machines alone.
