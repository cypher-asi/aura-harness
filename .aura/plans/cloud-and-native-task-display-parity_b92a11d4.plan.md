---
name: Group VM and native tasks by plan
overview: Use plan membership, not repeated plan captions, and retain completion ages.
created_at: 2026-12-08T16:56:56Z
updated_at: 2026-12-08T17:15:03Z
author: 12d51c0d41633e0a59e999518603ecc60e12645072dbda2e40ae4907a9d516c9
model: chatgpt/gpt-6.2-astra
machine: aura-rus711-12d5
todos:
- id: data
  content: Assign stable plan membership at task creation, inheriting parent membership.
  status: pending
- id: group
  content: List assignment plans and legacy work under plan headers, without repeated plan captions.
  status: pending
- id: check
  content: Verify VM and native producer output, render, and landing.
  status: pending
---

# Group VM and native tasks by plan

Use plan membership, not repeated plan captions, and retain completion ages.

## Todos

- [ ] Assign stable plan membership at task creation, inheriting parent membership.
- [ ] List assignment plans and legacy work under plan headers, without repeated plan captions.
- [ ] Verify VM and native producer output, render, and landing.

<!-- end of generated header: edit below -->

## Membership
Keep an authored plan whenever present. Otherwise give a task a stable assignment plan, shared with its descendants. Group both VM and native tasks by that identity; derive an explicitly labeled recovered plan for previously unassigned legacy work, without claiming an authored plan existed.

## Display and verification
Remove the plan line beneath individual tasks. Exercise group membership and completion ages with cloud fixtures and fixed relative time, run checks, and follow the PR through landing.
