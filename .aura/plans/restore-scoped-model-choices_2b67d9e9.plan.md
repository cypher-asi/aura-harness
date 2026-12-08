---
name: Restore scoped model choices
overview: Use durable explicit model choices for navigation and turn resolution without pinning inherited models.
created_at: 2026-12-07T23:00:06Z
author: a1f2d67ac26fdb75c5e21f369b8a1782b0b5070fb1080844c2697459e6bd8506
model: chatgpt/gpt-6.2-astra
machine: aura-rus698-a1f2
todos:
- id: trace
  content: Inspect selection and restoration
  status: pending
  phase: Trace
- id: fix
  content: Fix restoration and cover regressions
  status: pending
  phase: Build
- id: verify
  content: Run checks and ship
  status: pending
  phase: Verify
---

# Restore scoped model choices

Use durable explicit model choices for navigation and turn resolution without pinning inherited models.

## Todos

- [ ] Inspect selection and restoration
- [ ] Fix restoration and cover regressions
- [ ] Run checks and ship

<!-- end of generated header: edit below -->

## Implementation
Trace the picker and session restore paths, reuse existing persisted overrides where possible, and verify isolation across coordinators and agents. Exercise reset and inheritance before shipping.
