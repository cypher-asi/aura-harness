---
name: Restore main’s changelog check
overview: Compare the failing fragment with published notes and remove only duplicated content.
created_at: 2026-12-21T00:48:33Z
author: 76d58c21b356aa991216909937267227c472e88f500dacb519817427e16a775a
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-14
todos:
- id: compare
  content: Locate and compare the flagged note on current main.
  status: pending
- id: repair
  content: Remove repeated content, verify and ship.
  status: pending
---

# Restore main’s changelog check

Compare the failing fragment with published notes and remove only duplicated content.

## Todos

- [ ] Locate and compare the flagged note on current main.
- [ ] Remove repeated content, verify and ship.

<!-- end of generated header: edit below -->

## Verification
Run the existing harness changelog tests before and after the edit. Keep the published changelog and tests unchanged, then submit through the merge queue.
