---
name: Exclusive hub handoff
overview: Fence session startup with durable per-peer ownership and an explicit, offline, two-way handoff. Leave existing unpaired installations unchanged.
created_at: 2026-12-13T05:46:16Z
author: 877fcb3a625d6ca7c3d3cb8c116f38ddf0420e823ac90db794cea3435db14a37
model: chatgpt/gpt-6.3-astra
machine: aura-rus926-877f
todos:
- id: gate
  content: Implement durable peer handoff and session admission.
  status: pending
- id: verify
  content: Test failure and reconnect paths and document gates.
  status: pending
- id: ship
  content: Run checks and ship.
  status: pending
---

# Exclusive hub handoff

Fence session startup with durable per-peer ownership and an explicit, offline, two-way handoff. Leave existing unpaired installations unchanged.

## Todos

- [ ] Implement durable peer handoff and session admission.
- [ ] Test failure and reconnect paths and document gates.
- [ ] Run checks and ship.

<!-- end of generated header: edit below -->

## Protocol
Pair disposable stores with one identity and desktop as initial owner. Serialize admission and transfers with a local lock. Persist departure before delivering a generation-bound receipt to the peer. Never promote on timeout; recover lost responses by idempotent retry, or a fenced return. Require explicit reconciliation after a run before another admission.
## Verification
Exercise both directions, stale receipts, reconnects, crashes and concurrent admission. Document transport, store sync and rollout gates separately from ownership.
