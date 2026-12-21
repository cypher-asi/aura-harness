---
name: Check changelogs in the active Cargo checkout
overview: A shared target reused a binary with the first checkout’s absolute path. Use Cargo’s runtime package directory instead and verify both directions of cache reuse.
created_at: 2026-12-21T01:02:43Z
author: 76d58c21b356aa991216909937267227c472e88f500dacb519817427e16a775a
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-14
todos:
- id: root
  content: Use the runtime package root and guard against a stale checkout.
  status: pending
- id: test
  content: Verify with a shared target and ship the repair.
  status: pending
---

# Check changelogs in the active Cargo checkout

A shared target reused a binary with the first checkout’s absolute path. Use Cargo’s runtime package directory instead and verify both directions of cache reuse.

## Todos

- [ ] Use the runtime package root and guard against a stale checkout.
- [ ] Verify with a shared target and ship the repair.

<!-- end of generated header: edit below -->

## Verification
Exercise the unchanged validation in two temporary snapshots sharing a target. Check that the clean snapshot passes and only a snapshot with an injected duplicate fails. Keep live queue state untouched.
