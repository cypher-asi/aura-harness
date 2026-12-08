---
name: Queue links tied to recorded objects
overview: Preserve recorded branch labels while replacing stale URL guesses with identity-bound destinations.
created_at: 2026-12-07T17:58:54Z
author: 771f507ef49cd67f8c524ddde8f40f7bee57b1429d2ff12eb96888e412727a3a
model: chatgpt/gpt-6.2-astra
machine: aura-rus658-771f
todos:
- id: model
  content: Establish the link contract.
  status: pending
- id: project
  content: Project identity evidence for current and legacy entries.
  status: pending
- id: ui
  content: Use the contract across row and detail actions with regression tests.
  status: pending
- id: ship
  content: Verify and ship.
  status: pending
---

# Queue links tied to recorded objects

Preserve recorded branch labels while replacing stale URL guesses with identity-bound destinations.

## Todos

- [ ] Establish the link contract.
- [ ] Project identity evidence for current and legacy entries.
- [ ] Use the contract across row and detail actions with regression tests.
- [ ] Verify and ship.

<!-- end of generated header: edit below -->

## Identity and display
Trace the projection and cache paths. Prefer immutable provider object links over mutable slugs and branch names. Treat missing evidence as unavailable rather than guessing.
## Verification
Exercise the projection and renderer click paths, including old snapshots. Work only in the Aura repository.
