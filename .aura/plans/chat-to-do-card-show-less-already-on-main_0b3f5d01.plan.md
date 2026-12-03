---
name: 'Chat to-do card Show less: already on main'
overview: 'Main already has Show less on the chat''s to-do drawer: RUS247 landed it in queue entry q775, and RUS266''s q16 then shared it with the queue panel. Nothing gets built; the report says where the code is.'
created_at: 2026-12-03T06:36:42Z
author: 1a1f3d86dff2e37285ccc5b58c7d552c6abebd7928fd274789f32e1ef63369ca
model: claude/claude-opus-5-5
machine: aura-rus274-1a1f
todos:
- id: report
  content: Report to COO2 that q775 (RUS247) already landed it, shared via q16; change nothing.
  status: pending
---

# Chat to-do card Show less: already on main

Main already has Show less on the chat's to-do drawer: RUS247 landed it in queue entry q775, and RUS266's q16 then shared it with the queue panel. Nothing gets built; the report says where the code is.

## Todos

- [ ] Report to COO2 that q775 (RUS247) already landed it, shared via q16; change nothing.

<!-- end of generated header: edit below -->

## What main already does

The to-do card above the chat input is the to-do drawer in `aura-ui-terminal`. The desktop draws the same drawer on its grid, with the native chat on or off. RUS247's branch `aura/todo-drawer-show-less-rus247` added Show less to it. That is commit `cbaefdcd1`, which landed as queue entry **q775** in merge `98c2bee92`. Here is how it works:

- A click on `+N more` in the header (or `Alt+M`) loads the open to-dos a page of 20 at a time (`TODO_PAGE`). That shows every active to-do on a card like "5 active · 54 done". A `Show less` row then sits under the last one loaded.
- A click on `Show less` (or `Alt+L`) puts the drawer back the way it was, with `+N more` again. A maximized drawer loads items as you scroll, so it has no `Show less`.
- The code is in `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/todo_drawer/paging.rs` (`load_more_todos`, `show_less_todos`, `click_todo_less`) and in `renderer/todo_drawer/rows.rs`, where `Entry::ShowLess` is the row.
- The tests are `renderer/todo_drawer/tests/show_less.rs`, which covers click expand and collapse, `Alt+M`/`Alt+L`, a long scrolled list, maximized and hover. The desktop has `aura-desktop/src/shell/pointer/tests/todo_show_less.rs` for the grid and the native chat.

RUS266's q16 (`49326a730`, the change COO2 calls q809) went the other way. It moved this Show less row and its 20-row cap into the shared `renderer/list_drawer`, and the queued-messages panel now reuses that component. So the two lists already behave the same.

## The Finished to-dos case

No separate `+N more` sits under Finished to-dos. The header's `+N more` counts only open to-dos (`Fitted::hidden` in `rows.rs`). An opened history that doesn't fit scrolls with the wheel instead, so it has no link to toggle.

## Decision

Main already covers this, so the task says to change nothing: no branch, no commit, no merge queue entry. The report back to COO2 names the code and the queue entry. If COO2 wants the header link itself to read "Show less", instead of a row under the list, that is a new change to both drawers and needs its own task.
