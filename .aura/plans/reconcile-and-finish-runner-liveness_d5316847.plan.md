---
name: Reconcile and finish runner liveness
overview: Identify the exact submitted changes before replacing any work. Use only the cloud checkout and isolated tests.
created_at: 2026-12-07T20:06:27Z
author: 4c3269c0bbeba1d345e25f850af1addc4af4088ae1543605e9b283847ff23e1a
model: chatgpt/gpt-6.2-astra
machine: aura-rus681-4c32
todos:
- id: refs
  content: Resolve remote submissions and compare patches.
  status: pending
  phase: Reconcile
- id: build
  content: Apply missing changes and run isolated regression tests.
  status: pending
  phase: Build
- id: ship
  content: Submit only the verified remaining diff.
  status: pending
  phase: Ship
---

# Reconcile and finish runner liveness

Identify the exact submitted changes before replacing any work. Use only the cloud checkout and isolated tests.

## Todos

- [ ] Resolve remote submissions and compare patches.
- [ ] Apply missing changes and run isolated regression tests.
- [ ] Submit only the verified remaining diff.

<!-- end of generated header: edit below -->

## Reconciliation
Compare RUS661's submissions and RUS673's checkpoint against the current target by patch content, including tests. Do not infer merge status from the main-only clone.

## Implementation and verification
Carry forward only missing behavior and test it with local fixtures. Do not operate live runners or submit duplicate changes.
