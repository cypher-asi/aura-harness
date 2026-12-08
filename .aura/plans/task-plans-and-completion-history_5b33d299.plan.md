---
name: Task plans and completion history
overview: Show plan context under task rows and distinguish actual completion from later edits.
created_at: 2026-12-08T16:29:26Z
author: 12d51c0d41633e0a59e999518603ecc60e12645072dbda2e40ae4907a9d516c9
model: chatgpt/gpt-6.2-astra
machine: aura-rus711-12d5
todos:
- id: data
  content: Track actual completion and task-specific plan context.
  status: pending
- id: ui
  content: Render task plan and status text with deterministic tests.
  status: pending
- id: verify
  content: Check and ship the change.
  status: pending
---

# Task plans and completion history

Show plan context under task rows and distinguish actual completion from later edits.

## Todos

- [ ] Track actual completion and task-specific plan context.
- [ ] Render task plan and status text with deterministic tests.
- [ ] Check and ship the change.

<!-- end of generated header: edit below -->

## Data and display
Persist an optional completion timestamp on transitions, clear it on reopen, and leave historical unknowns unset. Preserve linked plans and give new unplanned tasks a task-specific starting plan. Display the plan and relative completion time without needing to open a task.

## Verification
Exercise status transitions, legacy records, and row output with fixed times; run the affected checks before queueing.
