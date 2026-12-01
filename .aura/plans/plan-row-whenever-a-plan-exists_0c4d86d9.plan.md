---
name: Plan row whenever a plan exists
overview: Move the plan row out of the to-do drawer into a small panel of its own, right under the chat body. It shows whenever the agent on screen has a named plan, with or without open to-dos or queued messages, and a click opens the plan. There stays one shared row.
created_at: 2026-12-01T18:37:40Z
author: 41a7c0504862771965be90d25ea76013d110e723ce3b4e6783b1094d4bdaecfb
model: claude/claude-opus-5-5
machine: aura-rus200-41a7
todos:
- id: pull
  content: Pull origin/main onto the branch
  status: pending
- id: app-state
  content: Add app/plan_bar.rs state, mouse, hover; remove plan bits from app/todo_drawer
  status: pending
- id: renderer
  content: Add renderer/plan_bar.rs (moved plan_lines, height, render) and the seventh chat-column row
  status: pending
- id: drawer
  content: Drop Entry::Plan from the drawer; split rows.rs item drawing into rows/item.rs
  status: pending
- id: mouse
  content: Wire plan_bar_mouse, pointer state and release_pointer
  status: pending
- id: tests
  content: Move and extend plan row tests (no to-dos, queue only, one row, click opens, none without plan)
  status: pending
- id: docs
  content: Update STYLEGUIDE.md and add the changelog fragment
  status: pending
- id: verify
  content: fmt, clippy, tests for aura-ui-terminal and aura-desktop, file-size check
  status: pending
- id: ship
  content: Pull main again and git_ship through the merge queue
  status: pending
---

# Plan row whenever a plan exists

Move the plan row out of the to-do drawer into a small panel of its own, right under the chat body. It shows whenever the agent on screen has a named plan, with or without open to-dos or queued messages, and a click opens the plan. There stays one shared row.

## Todos

- [ ] Pull origin/main onto the branch
- [ ] Add app/plan_bar.rs state, mouse, hover; remove plan bits from app/todo_drawer
- [ ] Add renderer/plan_bar.rs (moved plan_lines, height, render) and the seventh chat-column row
- [ ] Drop Entry::Plan from the drawer; split rows.rs item drawing into rows/item.rs
- [ ] Wire plan_bar_mouse, pointer state and release_pointer
- [ ] Move and extend plan row tests (no to-dos, queue only, one row, click opens, none without plan)
- [ ] Update STYLEGUIDE.md and add the changelog fragment
- [ ] fmt, clippy, tests for aura-ui-terminal and aura-desktop, file-size check
- [ ] Pull main again and git_ship through the merge queue

<!-- end of generated header: edit below -->

## How it works today

The plan row (`renderer/todo_drawer/plan_row.rs`, from 3a47d6c1) is one of the to-do drawer's entries, `rows::Entry::Plan`, inserted at the top of `rows::entries`. The drawer is drawn only while `App::todo_drawer_shown()` holds, which needs an open to-do, or a forced list. With no to-dos the plan disappears. The queued-messages panel (`renderer/queue_panel`) never had a plan row. The click and hover state for the row (`plan_row`, `plan_hovered`, `click_todo_plan`) sits in the drawer's state in `app/todo_drawer/mod.rs`.

The chat column is split by `chat_column_rows` in `renderer/mod.rs` into six rows: the chat, the drawer, the bench panel, the queue, the input and the footer. Each drawer is bordered left, right and bottom, and uses `join_divider` so that the border above it reads as a divider.

aura-desktop paints the terminal's cell grid, and nothing in it names the drawer or the queue. It needs no code change, but its tests are run as a check.

## The change: one plan bar above the drawer and the queue

The row becomes a panel of its own, the **plan bar**, placed straight under the chat body. That puts it above the to-do drawer, the bench panel and the queued messages, so one row heads whichever of them is showing, and it still shows when none of them are.

- The bar shows when no `no_agent_on_screen()` holds and `active_plan()` has a non-empty name. This is the same check the drawer used for its plan entry. The bar does not depend on to-dos or the queue.
- It looks as the row does now: two lines plus its bottom border. The first line is `▤ name` with the `3/5` progress at the right. The second is `plan` or `plan · building`. The row is lit with `surface_hover` under the pointer.
- `chat_column_rows` grows to seven rows: chat, plan bar, drawer, bench, queue, input, footer. On a short screen the bar gives up rows after the queue and the bench panel, but before the drawer. The drawer is still the first to go short. A small helper hands each panel the rows still left, in that order, so the function stays under 50 lines. The `chat_column[i]` indices in `render_below_chat` move by one.

## Code moves

- `renderer/todo_drawer/plan_row.rs` becomes `renderer/plan_bar.rs`. It keeps `plan_lines` and adds `height(app)` and `render(frame, area, app, theme)`. `render` draws the bordered block, calls `join_divider` and records the row's area and the plan's path on the `App`.
- The drawer loses `Entry::Plan`, `PLAN_ROWS`, the plan's share of the history row's gap (`gap = !rows.is_empty()`), the `Drawn.plan` field and the `set_todo_plan_row` call. That keeps one row, not two copies.
- A new `app/plan_bar.rs` holds `PlanBar { row: Option<(Rect, String)>, hovered: bool }` as an `App` field. Its methods are:
  - `plan_bar_shown`, `set_plan_bar_row` and `plan_bar_hovered`.
  - `plan_bar_mouse`: a left press opens the plan with `open_plan_at(path, None)` after `clear_selection`, and a move or release updates the hover.
  - `plan_bar_pointer_state` and `drop_plan_bar_hover`.
- The drawer's plan fields and functions are removed from `app/todo_drawer/mod.rs`.
- In `app/mouse.rs`, `mouse_on_chrome` asks `plan_bar_mouse` beside `queue_mouse` and `todo_drawer_mouse`, and `handle_mouse`'s redraw state adds `plan_bar_pointer_state()`. `release_pointer` in `app/modal.rs` drops the bar's hover.
- `renderer/todo_drawer/rows.rs` is already 538 lines on main, over the 500-line limit. The item drawing (`item_lines` through `short_duration`) moves into `rows/item.rs` so the file ends under the limit. If RUS202's split of UI files lands first and already splits it, I follow that layout instead.

## Tests

`renderer/todo_drawer/tests/plan_row.rs` moves to `renderer/plan_bar/tests.rs`, or to `renderer/tests/plan_bar.rs` if `plan_bar` stays a single file, and grows to cover:

- With open to-dos, the row sits above the drawer's header, with its stage line `plan · building`, its progress, and `plan` when there is no stage.
- With no to-dos and nothing queued, the row still shows. This is the bug this task fixes.
- With queued messages and no to-dos, the row sits above the queue panel's header.
- With both to-dos and queued messages, exactly one `▤` row shows on screen, above both.
- No row without a plan, for a plan with an empty name, or with no agent on screen.
- A click on the row opens the plan document. The test uses a tempdir sandbox with a `.aura/plans/*.plan.md` file and checks that `detail_view()` is `DetailView::Plan`. A click elsewhere opens nothing.
- On a short screen the row still fits, and the drawer gives up its rows first.

The existing test `side_panel_tabs::…plan…` finds the first row naming the plan, which is still the TASKS row near the top of the screen. It is checked, not changed.

## Docs and shipping

- In `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, the plan paragraph moves out of the to-do drawer bullet into a new **Plan row** bullet. It says the row shows whenever the agent on screen has a plan, under the chat body and above the drawer, bench and queue. It keeps the same look, and a click opens the plan.
- A changelog fragment goes in `repos/aura-harness/changelog.d/plan-row-whenever-a-plan-exists-rus200.md`.
- Pull origin/main before starting and again before shipping, since RUS202 is splitting UI files. Run `cargo fmt`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`, and `cargo test -p aura-ui-terminal` and `-p aura-desktop` from `repos/aura-harness`, plus `scripts/check_file_size.sh` for the touched files. Then `git_ship`.

## What could go wrong

- Screen-text tests that count rows under the chat may shift by three rows when a plan is set. The full aura-ui-terminal suite is the check, and any test that breaks is fixed in place.
- RUS202's splits may move `renderer/mod.rs`, `app/mouse.rs` or the drawer files. If a conflict could change behavior, I keep both sides and message RUS202 rather than guess.
