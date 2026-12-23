---
name: Bind archive cancellation to saved identity
overview: Carry the saved machine name and owner tag to fleet teardown and reject missing, conflicting or ambiguous inventory before cancellation.
created_at: 2026-12-23T07:19:37Z
author: 0b27ebf46f629242fda6df8fe2d2d17f97d8c3771f7b7b7f7200363097f90def
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-66
todos:
- id: bind
  content: Bind fleet cancellation to the persisted archive identity.
  status: pending
- id: test
  content: Exercise mismatches and exact recovery in disposable tests.
  status: pending
- id: ship
  content: Run gates and queue the change.
  status: pending
---

# Bind archive cancellation to saved identity

Carry the saved machine name and owner tag to fleet teardown and reject missing, conflicting or ambiguous inventory before cancellation.

## Todos

- [ ] Bind fleet cancellation to the persisted archive identity.
- [ ] Exercise mismatches and exact recovery in disposable tests.
- [ ] Run gates and queue the change.

<!-- end of generated header: edit below -->

## Recovery invariant
Require one matching allocation and verify its name and owner against the saved archive, never infer them from inventory. Preserve provider acknowledgement and retry behavior.
## Verification
Exercise disposable restart fixtures, run local Rust gates, then submit through the queue. No live operations.
