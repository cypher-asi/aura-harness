---
name: Durable member controls
overview: Route stop and move requests through guarded lifecycle handlers and verify failure paths with isolated tests.
created_at: 2026-12-07T20:18:35Z
author: 56fdb98b94d080c3d74f101525073566c28a11dd6146ab32f17e9bee9252f218
model: chatgpt/gpt-6.2-astra
machine: aura-rus685-56fd
todos:
- id: stop
  content: Implement stop barrier and cancellation.
  status: pending
  phase: Build
- id: move
  content: Harden placement transfer and expose coordinator moves.
  status: pending
  phase: Build
- id: test
  content: Verify and ship.
  status: pending
  phase: Validation
---

# Durable member controls

Route stop and move requests through guarded lifecycle handlers and verify failure paths with isolated tests.

## Todos

- [ ] Implement stop barrier and cancellation.
- [ ] Harden placement transfer and expose coordinator moves.
- [ ] Verify and ship.

<!-- end of generated header: edit below -->

## Stop
Persist the stop barrier and apply it before automatic scheduling. Interrupt active execution and distinguish uncertain remote cancellation from acknowledgement.

## Placement
Expose explicit coordinator moves and harden ownership transfer against stale and failed operations. Exercise fake or temporary resources only.
