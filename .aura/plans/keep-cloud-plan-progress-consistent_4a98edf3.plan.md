---
name: Keep cloud plan progress consistent
overview: Trace explicit todo statuses from the cloud node to the hub, task drawer and chat card, then fix divergent live and reconnect paths.
created_at: 2026-12-20T23:12:16Z
author: 412357785788fa5ed98906f2a4f788536733903f26ff27e7461a891e664590fc
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-17
todos:
- id: trace
  content: Trace cloud updates and identify reproducible divergence.
  status: pending
- id: fix
  content: Align live and restored plan projections and add regression coverage.
  status: pending
- id: verify
  content: Verify disposable fixtures, lint and ship.
  status: pending
---

# Keep cloud plan progress consistent

Trace explicit todo statuses from the cloud node to the hub, task drawer and chat card, then fix divergent live and reconnect paths.

## Todos

- [ ] Trace cloud updates and identify reproducible divergence.
- [ ] Align live and restored plan projections and add regression coverage.
- [ ] Verify disposable fixtures, lint and ship.

<!-- end of generated header: edit below -->

## Investigation
Compare streamed lists, tool results and record replay against the hub's tracked plan. Different timestamps cannot establish a discrepancy by themselves.

## Implementation
Keep explicit per-item statuses, including parallel and out-of-order work. Make live and restored plan projections agree without inferring completion from position.

## Verification
Exercise disposable fixtures and deterministic regressions, run formatting, tests and Clippy, and ship with rollout notes. Do not touch live agents or plans.
