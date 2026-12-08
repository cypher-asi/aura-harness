---
name: Isolate named file stash snapshots
overview: Build a standard stash from selected index entries and working files using a private index. Anchor it before cleaning any selected path.
created_at: 2026-12-08T16:46:45Z
author: 0d67cd8c4f75fbd796780f8c4f7e0e8eb1c83c4f06087344d222e15e537a699c
model: chatgpt/gpt-6.2-astra
machine: aura-rus712-0d67
todos:
- id: implementation
  content: Implement isolated Git snapshots and guarded cleanup.
  status: pending
- id: tests
  content: Exercise round-trip, refusals and failure behavior.
  status: pending
- id: docs
  content: Document recovery and limitations.
  status: pending
- id: ship
  content: Verify and submit to the merge queue.
  status: pending
---

# Isolate named file stash snapshots

Build a standard stash from selected index entries and working files using a private index. Anchor it before cleaning any selected path.

## Todos

- [ ] Implement isolated Git snapshots and guarded cleanup.
- [ ] Exercise round-trip, refusals and failure behavior.
- [ ] Document recovery and limitations.
- [ ] Verify and submit to the merge queue.

<!-- end of generated header: edit below -->

## Recovery and failure
Keep both trees based on HEAD so `git stash apply --index <id>` can recover only the selected deltas. Keep the existing checkout lock, validate paths, and never clean when snapshot creation or storage fails. Verify behavior with disposable repositories.
