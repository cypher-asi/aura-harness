---
name: Cloud hub owner plan continuity
overview: Bind cloud plan refresh to the verified owner’s vault without a desktop session.
created_at: 2026-12-13T05:46:30Z
author: a13297298bec025ef534b69fb984908590fff0227a4c98562e1a29bedcf9fce0
model: chatgpt/gpt-6.3-astra
machine: aura-rus927-a132
todos:
- id: adapter
  content: Add owner-scoped VaultPlans constructor and refresh checks.
  status: pending
- id: tests
  content: Verify expiry and revocation without service keys.
  status: pending
---

# Cloud hub owner plan continuity

Bind cloud plan refresh to the verified owner’s vault without a desktop session.

## Todos

- [ ] Add owner-scoped VaultPlans constructor and refresh checks.
- [ ] Verify expiry and revocation without service keys.

<!-- end of generated header: edit below -->

## Credential boundary
Use the existing AuthManager refresh lock and vault. Reject unrelated owners, inactive links and expired results. Clear revoked values through PlanSync rather than retaining stale bearers. Keep registration and provisioning external.
## Verification
Exercise the owner adapter with local fixtures and run crate tests and lint.
