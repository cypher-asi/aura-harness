---
name: Seeded formatting reuse
overview: Measure duplicate harness formatting and reuse only a verified clean result within one seeded preship.
created_at: 2026-12-20T23:47:59Z
author: a3e6d7a3d8a4fe165012a7686b93f390185cf3b703970f241f3d6f59fd99a104
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-13
todos:
- id: trace
  content: Confirm the seeded command and baseline.
  status: pending
- id: implement
  content: Scope reuse to one preship and test fallback.
  status: pending
- id: measure
  content: Record timings and decision and ship if beneficial.
  status: pending
---

# Seeded formatting reuse

Measure duplicate harness formatting and reuse only a verified clean result within one seeded preship.

## Todos

- [ ] Confirm the seeded command and baseline.
- [ ] Scope reuse to one preship and test fallback.
- [ ] Record timings and decision and ship if beneficial.

<!-- end of generated header: edit below -->

## Decision
Keep independent queue commands unchanged. Inspect the benchmark on refreshed main and use a single invocation with private state, falling back to normal formatting whenever identity is uncertain.
## Verification
Exercise changed inputs, nonzero results and fresh runs. Compare real formatting wall time including validation overhead and ship only a net win.
