---
name: Explicit channel runner handoff
overview: Route coordinator and UI requests through one guarded handoff and distinguish requested placement from observed execution.
created_at: 2026-12-07T20:17:16Z
author: 3686f0debe4d8226d396ccdcd2efa86701948ba58eb0d4090ab5d06394d2a6bd
model: chatgpt/gpt-6.2-astra
machine: aura-rus687-3686
todos:
- id: backend
  content: Implement guarded backend transfer and tests.
  status: pending
  phase: Implementation
- id: inputs
  content: Connect UI and coordinator inputs to the same operation.
  status: pending
  phase: Implementation
- id: verify
  content: Verify behavior and ship.
  status: pending
  phase: Verification
---

# Explicit channel runner handoff

Route coordinator and UI requests through one guarded handoff and distinguish requested placement from observed execution.

## Todos

- [ ] Implement guarded backend transfer and tests.
- [ ] Connect UI and coordinator inputs to the same operation.
- [ ] Verify behavior and ship.

<!-- end of generated header: edit below -->

## Ownership
Use the existing queue lease, never an override that steals a live owner's work. Refuse transfers where the authoritative queue or owner cannot be verified. Keep runner health reporting with RUS684.

## Verification
Exercise local and cloud roles using isolated cloud fixtures, never the live queue.
