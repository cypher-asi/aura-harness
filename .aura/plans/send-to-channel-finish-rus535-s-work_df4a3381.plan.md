---
name: 'Send to channel: finish RUS535''s work'
overview: 'RUS535''s branch already covers the whole ask in both UIs. This plan carries it on a branch of mine that merges cleanly into main, checks it against the repo gates and fixes anything they catch. It also closes one gap: a running item''s menu offers no way to stop it.'
created_at: 2026-12-06T03:19:33Z
author: 49fc12ca66c842f8383b3aba2e418f427b79484d1fcd9fa3edc96d11e5a0a64b
model: claude/claude-opus-5-5
machine: aura-rus561-49fc
todos:
- id: branch
  content: git_start_task, then merge origin/aura/right-click-send-message-task-to-another-rus535 into it
  status: pending
- id: gates
  content: Run fmt check, clippy -D warnings, touched-crate tests and check_file_size.sh; fix any failure
  status: pending
- id: stop-gap
  content: Offer Stop on any running sent message or to-do (movable_sent / movable_todo) with failing-first tests
  status: pending
- id: docs
  content: Update the Stop sentence in docs/todo-and-queue-edits.md and add a changelog.d entry
  status: pending
- id: ship
  content: Re-run the gates and git_ship
  status: pending
---

# Send to channel: finish RUS535's work

RUS535's branch already covers the whole ask in both UIs. This plan carries it on a branch of mine that merges cleanly into main, checks it against the repo gates and fixes anything they catch. It also closes one gap: a running item's menu offers no way to stop it.

## Todos

- [ ] git_start_task, then merge origin/aura/right-click-send-message-task-to-another-rus535 into it
- [ ] Run fmt check, clippy -D warnings, touched-crate tests and check_file_size.sh; fix any failure
- [ ] Offer Stop on any running sent message or to-do (movable_sent / movable_todo) with failing-first tests
- [ ] Update the Stop sentence in docs/todo-and-queue-edits.md and add a changelog.d entry
- [ ] Re-run the gates and git_ship

<!-- end of generated header: edit below -->

## What the branch already covers

The plan file RUS535 wrote (`send-to-channel-from-the-right-click-menu_24176ddb.plan.md`) is in neither this clone nor the branch, so I checked the branch's diff (`origin/aura/right-click-send-message-task-to-another-rus535`, 61 files) against the ask directly. q1256 has not reached the queue yet: no PR exists, and the queue last merged q1242. The branch merges cleanly into current main (`git merge-tree` reports no conflicts).

Every part of the ask is built:

- **Queued message.** The terminal's dock menu (`context_menu/dock.rs`) gains **Send to channel ▸**, which opens a submenu of the other channels (`context_menu/channel_move/`). The queue panel can reach it from the keyboard with Shift+Up and then Menu or Shift+F10. The desktop draws the queue panel through the terminal grid, so it gets the same menu.
- **Task.** Plan-card to-dos have the item in the grid chat (`PlanCard::todo_at_row`) and in the desktop chat (`SpotKind::PlanTodo`, `shell/pointer/chat.rs`). TASKS rows have it too (`app/tasks/moves.rs`).
- **Sent message.** Right-clicking it offers Stop, which sends `UiEvent::Cancel` for that agent only. After that, **Send to channel** works. The session side (`aura-app/src/event_loop/channels/moves.rs`) moves the item and refuses anything still running. It marks the source row "↪ moved to #slug" and saves that mark in the chat notes so it survives a restart.
- The branch also has a new `UiEvent::SendToChannel`, the todo notes `<todo_moved>` and `<todo_added>`, tests in all three layers (app, terminal, desktop), a docs section in `docs/todo-and-queue-edits.md` and a changelog entry.

The "5 of 9 steps" count looks like the plan's status was never updated. Nothing in the diff is half-built. Two things are still unverified. First, whether the branch passes the gates once merged with current main. Second, one usability gap.

## The gap: no Stop on an older running item

In `context_menu/channel_move/mod.rs`, `movable_sent` sets `stoppable: running && newest`, and `movable_todo` sets `stoppable: running && state == InProgress`. While the agent works, right-clicking an older sent message or a pending to-do shows **Send to channel** greyed with the hint "stop it first", but the same menu has no Stop. The ask says to stop the item and then send it, so the item's own menu should offer that. Stop already acts on the whole agent (`UiEvent::Cancel(agent_id)`), so offering it whenever the item counts as running changes nothing in the session.

The fix is to set `stoppable` to `running` in both functions. I will also update the Stop sentence in `docs/todo-and-queue-edits.md` and change or add tests in `aura-ui-terminal/src/app/context_menu/tests/channel_moves.rs`. One test checks that an older sent message offers Stop while the agent is busy. Another checks the same for a pending to-do while its agent works. Both fail on RUS535's code.

## How it ships either way

I will start my own branch off main and merge RUS535's branch into it. I will not push RUS535's branch. Then:

- If q1256 lands first, my branch adds only the gap fix and any gate fixes.
- If q1256 fails, my branch carries RUS535's commits along with the fixes, so landing it lands everything.

## Checks

These run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test` for the crates the branch touches: `aura-ui`, `aura-ui-widgets`, `aura-ui-terminal`, `aura-app`, `aura-desktop` and `aura-exec-tools`
- `bash scripts/check_file_size.sh`

Several files already sit at 480 to 500 lines (`renderer/chat_lines/mod.rs` and `events/event.rs` are at exactly 500). Any growth there has to be split out into a submodule rather than added in place. The changelog entry goes in `repos/aura-harness/changelog.d/<my branch suffix>.md`.

## Decisions

- **Reuse RUS535's branch rather than rebuild.** It is complete and merges cleanly.
- **Stop shows whenever Send to channel is greyed for a running agent,** not only on the newest message or the in-progress to-do.
- **Ship on my branch even if q1256 is still waiting.** A duplicate of RUS535's commits is harmless to the queue, and it guarantees the work lands if q1256 fails.
