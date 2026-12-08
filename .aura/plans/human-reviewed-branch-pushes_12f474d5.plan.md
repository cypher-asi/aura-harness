---
name: Human-reviewed branch pushes
overview: Keep queue submission as the default. Add an explicit opt-out to git_push after the existing push checks.
created_at: 2026-12-08T01:36:01Z
author: 40ccf157d9d4158d91829e334fd84f62bd9eee50b91a2410e094096479cdcb60
model: chatgpt/gpt-6.2-astra
machine: aura-rus704-40cc
todos:
- id: tool
  content: Implement the option in the tool and cover real pushes.
  status: pending
- id: consumer
  content: Audit queue consumers and prevent legacy reconstruction.
  status: pending
- id: ship
  content: Update guidance, run checks, and ship.
  status: pending
---

# Human-reviewed branch pushes

Keep queue submission as the default. Add an explicit opt-out to git_push after the existing push checks.

## Todos

- [ ] Implement the option in the tool and cover real pushes.
- [ ] Audit queue consumers and prevent legacy reconstruction.
- [ ] Update guidance, run checks, and ship.

<!-- end of generated header: edit below -->

## Contract
Advertise `enqueue: false` for review-only pushes. Return `queued: false` without a queue marker. Preserve existing default results and make sure legacy result recovery cannot queue a review-only push.

## Verification
Exercise the tool against a bare origin and verify consumer behavior and existing safeguards.
