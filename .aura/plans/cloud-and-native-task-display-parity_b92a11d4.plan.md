---
name: Cloud and native task display parity
overview: Exercise both task producers feeding the same Tasks tab, not two copies of a renderer-only fixture.
created_at: 2026-12-08T16:56:56Z
author: 12d51c0d41633e0a59e999518603ecc60e12645072dbda2e40ae4907a9d516c9
model: chatgpt/gpt-6.2-astra
machine: aura-rus711-12d5
todos:
- id: test
  content: Cover VM and native task producers in cloud fixture tests.
  status: pending
- id: check
  content: Verify completed task presentation and ship.
  status: pending
---

# Cloud and native task display parity

Exercise both task producers feeding the same Tasks tab, not two copies of a renderer-only fixture.

## Todos

- [ ] Cover VM and native task producers in cloud fixture tests.
- [ ] Verify completed task presentation and ship.

<!-- end of generated header: edit below -->

## Verification boundary
Use the cloud member fixture and the VM turn stream for remote work. Drive the native session's task lifecycle in the fixture workspace and verify the resulting task updates contain the plan and the actual completion timestamp. Verify the shared rendering against fixed time. Do not involve the merge-queue runner: it executes builds, not agent tasks.
