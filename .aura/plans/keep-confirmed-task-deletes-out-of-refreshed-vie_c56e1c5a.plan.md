---
name: Keep confirmed task deletes out of refreshed views
overview: Keep confirmed deletes visible as a single consistent UI change while the existing persistence operation runs. Reconcile the affected row on failure without discarding unrelated updates.
created_at: 2026-12-07T19:38:20Z
author: ed11e0347715cbe6ed419a33dca33fbe231002e4cbacd7b6ee21873a12912bfe
machine: local
todos:
- id: state
  content: Trace the current target’s Delete handler and implement scoped optimistic reconciliation.
  status: completed
  assignee: implement
  phase: Build
- id: tests
  content: Cover confirmation, stale refresh and failure with deterministic tests.
  status: completed
  assignee: tests
  phase: Verify
- id: ship
  content: Run formatting, tests and lint, record the changelog and ship.
  status: in_progress
  phase: Ship
---

# Keep confirmed task deletes out of refreshed views

Keep confirmed deletes visible as a single consistent UI change while the existing persistence operation runs. Reconcile the affected row on failure without discarding unrelated updates.

## Todos

- [x] Trace the current target’s Delete handler and implement scoped optimistic reconciliation. (@implement)
- [x] Cover confirmation, stale refresh and failure with deterministic tests. (@tests)
- [~] Run formatting, tests and lint, record the changelog and ship.

<!-- end of generated header: edit below -->

## Existing deletion boundary
The inspected TASKS menu in `app/tasks/actions.rs` has no standalone Delete operation. The docked to-do menu in `app/context_menu/dock.rs` does: it confirms by stable ID and `note_todo_edit` immediately removes the row from the HUD. The event loop in `event_loop/ui_events/todos.rs` applies or steers the edit, or warns and sends the session again. Recheck these paths on the fresh target branch before editing; use the existing task Delete handler if the target has since added one. Do not invent a destructive action or change what is persisted.

## Keep refresh and delete ordered
Track confirmed removals by owner and stable row ID outside the incoming list snapshot. Apply this filter at the shared projection boundary so refreshes can still update other rows. Rebuild the visible rows and their counts together, and clear or repair selection and detail by identity rather than retaining an index into a changed list. Retire the filter only when older refreshes can no longer reintroduce the row. On dispatch failure or a rejected delete, release only the matching filter, reconcile from current authoritative data and surface the error.

## Prove the ordering
Extend the relevant menu and event-loop tests with controlled snapshots and outcomes rather than timing assumptions. Exercise confirmation, immediate disappearance, stale refresh, successful reconciliation, and failed deletion with another row updated concurrently. Verify formatting, affected crate tests and Clippy, add the project changelog entry and ship from the isolated worktree.
