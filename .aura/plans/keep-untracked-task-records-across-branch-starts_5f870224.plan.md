---
name: Keep untracked task records across branch starts
overview: Classify only untracked task-record JSON files as harness metadata. Keep tracked changes and other untracked paths subject to the existing guard.
created_at: 2026-12-08T01:35:46Z
author: c33259f1ff2ba25741da1fce572c231c51fb367a44e35c7e378357dcd529bed5
model: chatgpt/gpt-6.2-astra
machine: aura-rus705-c332
todos:
- id: guard
  content: Update the task-start preflight.
  status: pending
- id: tests
  content: Add regression coverage using disposable checkouts.
  status: pending
- id: ship
  content: Verify and ship.
  status: pending
---

# Keep untracked task records across branch starts

Classify only untracked task-record JSON files as harness metadata. Keep tracked changes and other untracked paths subject to the existing guard.

## Todos

- [ ] Update the task-start preflight.
- [ ] Add regression coverage using disposable checkouts.
- [ ] Verify and ship.

<!-- end of generated header: edit below -->

## Guard
Use Git's own exclude-pattern matching for untracked paths without excluding tracked status. Do not edit records, the index, or ignore configuration. Keep checkout non-forced so collisions refuse safely.

## Verification
Exercise isolated Git repositories with records alone, records beside user files, and tracked changes. Run crate checks and queue the change.
