---
name: Show less in the queued-messages panel
overview: Make the queued-messages panel's "+N more" expand the list, with a "Show less" row that takes it back to the short view, sharing the to-do drawer's Show less row and size cap. It is the only "+N more" in the queue and task views that does not collapse yet, and one change in aura-ui-terminal covers the terminal and the desktop.
created_at: 2026-12-03T05:50:36Z
author: decc86c1cb2dfeb8a8029aa99bb688aab6581220f0481ffeb93c39b3d436a0db
model: claude/claude-opus-5-5
machine: aura-rus266-decc
todos:
- id: start
  content: git_start_task for the queue Show less work
  status: pending
- id: shared
  content: Move SHOW_LESS, show_less_line and MAX_LOADED_ROWS into renderer/list_drawer; re-export in todo_drawer/rows.rs
  status: pending
- id: app
  content: Add expanded state, QueueSpot::Less, QueueAreas.less and paging.rs (expand, show_less_queue) in app/queue_panel
  status: pending
- id: render
  content: Draw the Show less row and the expanded height in renderer/queue_panel
  status: pending
- id: tests-term
  content: Split queue_panel tests into tests/mod.rs, add tests/show_less.rs, update the paging test
  status: pending
- id: tests-desktop
  content: Share desktop test helpers in support.rs and add pointer/tests/queue_show_less.rs
  status: pending
- id: docs
  content: Update module docs, STYLEGUIDE.md and add the changelog.d entry
  status: pending
- id: verify
  content: Run fmt, workspace clippy -D warnings, crate tests and check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Show less in the queued-messages panel

Make the queued-messages panel's "+N more" expand the list, with a "Show less" row that takes it back to the short view, sharing the to-do drawer's Show less row and size cap. It is the only "+N more" in the queue and task views that does not collapse yet, and one change in aura-ui-terminal covers the terminal and the desktop.

## Todos

- [ ] git_start_task for the queue Show less work
- [ ] Move SHOW_LESS, show_less_line and MAX_LOADED_ROWS into renderer/list_drawer; re-export in todo_drawer/rows.rs
- [ ] Add expanded state, QueueSpot::Less, QueueAreas.less and paging.rs (expand, show_less_queue) in app/queue_panel
- [ ] Draw the Show less row and the expanded height in renderer/queue_panel
- [ ] Split queue_panel tests into tests/mod.rs, add tests/show_less.rs, update the paging test
- [ ] Share desktop test helpers in support.rs and add pointer/tests/queue_show_less.rs
- [ ] Update module docs, STYLEGUIDE.md and add the changelog.d entry
- [ ] Run fmt, workspace clippy -D warnings, crate tests and check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What has a "+N more" today

I went through every queue and task view for "+N more" expanders. The desktop draws the terminal UI's grid, and only the chat body is painted natively, so each view below is one renderer in `crates/ui/aura-ui-terminal` that serves both front ends.

| View | Expander | What to do |
|---|---|---|
| Chat to-do drawer (`renderer/todo_drawer`) | `+N more`, then `Show less` (RUS247) | Already collapses. Only its Show less row moves into shared code. |
| Queued-messages panel (`renderer/queue_panel`, "3 queued · 2 from agents") | `+N more` in the header pages to the next five entries and wraps back to the first page. It never expands and has no Show less. | **Change it.** |
| Channel QUEUE tab (`renderer/channel_queue`): queued, landed and failed entries and the by-day groups | None. Day headings fold. `N older merges` loads more as the list scrolls. | Leave it alone and mention it in the report. |
| TASKS tab (member plans and their todos, `renderer/tasks`) | None. Plans fold with ▾/▸ and the list scrolls. `N hidden tasks` is only a filter note. | Leave it alone and mention it in the report. |
| MEMBERS (`renderer/members.rs`) | None, it is a scrolling list. | Leave it alone. |

So the build changes one view, the queued-messages panel, and moves the to-do drawer's Show less pieces into `renderer/list_drawer`. That is the module both drawers already share for their look.

## Shared pieces in list_drawer

The following move from `renderer/todo_drawer/rows.rs` to `renderer/list_drawer/mod.rs` as `pub(crate)`:

- `SHOW_LESS`, the text "Show less".
- `show_less_line(hovered, theme)`. It draws a blank icon lead and then the text, `muted`, or `foreground` under the pointer. This is what the chat task list draws.
- `MAX_LOADED_ROWS` (20), documented as the most rows a list drawer takes when expanded.

`todo_drawer/rows.rs` re-exports them with `pub(super) use`, so its code and tests keep their imports unchanged. The module doc of `list_drawer` changes to say that `+N more` expands and a Show less row collapses.

## How the queue panel will behave

- **Short view**, which is the default and unchanged: at most `MAX_VISIBLE_ROWS` (5) entries, with `+N more` in the header while entries are off screen.
- **Clicking `+N more` in the short view expands the panel.** It shows up to `EXPANDED_ENTRIES = (MAX_LOADED_ROWS - 1) / ITEM_ROWS` (9) entries. Under the last entry on screen is a Show less row, so the panel is at most 20 rows tall, the same cap as the to-do drawer.
- **Longer queues while expanded:** the wheel scrolls the window. The header still counts the entries off screen, and clicking it pages on as it does today.
- **Clicking Show less** returns the short view: the same first entry as before, and `+N more` again.
- **Automatic return to the short view:** folding the panel, switching agents (`leave_queue_panel`), or the queue shrinking to five entries or fewer (`settle_queue_panel`).
- **Hover:** Show less lights under the pointer the same way `+N more` does.
- **Keys:** I am adding none. The panel's `+N more` has no key today, and `Alt+L` belongs to the to-do drawer.

## App side (`src/app/queue_panel/`)

- `QueuePanel` gets `expanded: Option<usize>`. It holds the first entry the short view showed, so Show less can restore exactly that view.
- `QueueSpot` gets a `Less` variant.
- `QueueAreas` gets `less: Option<Rect>`, where the Show less row was drawn.
- A new `paging.rs` takes `scroll_queue`, `queue_scroll_rows` and `queue_more` out of `mod.rs`, which is at 485 lines. `paging.rs` also adds:
  - `queue_expanded()`, which is true only while `expanded` is set and the queue has more than `MAX_VISIBLE_ROWS` entries.
  - A change to `queue_more()`: in the short view, with more than five entries, it saves the first entry shown and expands. Otherwise it pages as it does today.
  - `show_less_queue() -> bool`, which restores the saved scroll and clears `expanded` and the hover.
- In `mod.rs`:
  - `queue_spot_at` checks `areas.less` before the header and returns `QueueSpot::Less`.
  - `toggle_queue_collapsed`, `leave_queue_panel` and `settle_queue_panel` clear `expanded` in the cases listed above.
  - The `MAX_VISIBLE_ROWS`, `QueueSpot::More` and module docs (the mouse paragraph) are updated.
- `mouse.rs`: a left press on `QueueSpot::Less` calls `show_less_queue()`. `queue_pointer_state` already includes the hover, so moving onto the row redraws it lit.

## Renderer side (`src/renderer/queue_panel/mod.rs`)

- A `max_shown(app)` helper returns `EXPANDED_ENTRIES` while expanded and `MAX_VISIBLE_ROWS` otherwise. Both `height` and `render` use it.
- `height` adds one row for Show less while expanded.
- `render` keeps that row free when it works out how many entries fit. The entries stop one row above the bottom, and a new `render_less` helper draws `list_drawer::show_less_line` straight under the last entry and returns its `Rect` for `QueueAreas.less`. `render` stays under 50 lines.
- The module doc's diagram and text gain the Show less row.

## Tests

The terminal renderer tests move from `renderer/queue_panel/tests.rs` to `tests/mod.rs`, because the file would otherwise pass 500 lines. Its helpers (`queue_of`, `rows`, `row_with`, `press`) become `pub(super)`, and a `rows_in(app, height)` helper takes a taller screen so nine entries fit. The new tests go in `tests/show_less.rs`:

- **Expand, collapse, expand.** Eight entries show `+3 more`, `m5 ` and no `m6 ` or `Show less`. Clicking `+3 more` shows `m8 ` with `Show less` on the row under its detail and no ` more`. Clicking `Show less` gives text rows identical to the first screen. Clicking `+3 more` again expands again.
- **A long queue.** Fourteen entries: `+9 more` expands to `m1`–`m9` with `+5 more` and `Show less`. A second click pages on to `m14 ` with Show less still drawn. Show less brings back `m1`–`m5` and `+9 more`.
- **Hover.** Show less is `muted`, and `foreground` once the pointer moves onto it.
- **Automatic short view.** Folding and reopening, a queue that shrinks to five entries, and an agent switch each bring back the short view with no Show less.

The existing test `more_in_the_header_and_the_wheel_show_the_next_entries` assumed the first click pages. It is rewritten with 14 entries: the first click expands, the second pages on, and the wheel scrolls back.

On the desktop, a new `crates/surface/aura-desktop/src/shell/pointer/tests/queue_show_less.rs` is added in `pointer/tests/mod.rs`. It runs for both the grid chat and `set_host_chat(true)`:

1. It seeds eight queued entries with `UiCommand::SetQueue` and finds `+N more` on screen.
2. It clicks `+N more` and checks that Show less appears and more entries are drawn.
3. It clicks Show less and checks that the same `+N more` is back and Show less is gone.
4. It clicks `+N more` again and checks the panel expands again.

The helpers `cell_of`, `more_label` and `click_on` move from `todo_show_less.rs` into `pointer/tests/support.rs` so both tests share them.

## Docs and checks

- In `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, the "Queued panel" paragraph describes the expand and Show less behavior, and the "List drawers" paragraph mentions the shared Show less row.
- The changelog entry goes in `repos/aura-harness/changelog.d/show-less-in-task-queue-lists-rus266.md`.

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal queue_panel`, then the full `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship`. The report to COO2 lists the changed view and the views left alone (QUEUE tab, TASKS, MEMBERS), with why.

## Decisions

- **Only the queued-messages panel changes.** The QUEUE tab and the member plan lists (TASKS) have no "+N more" to collapse: they fold by day or plan and scroll. As the assignment asks, they are left alone and named in the report.
- **The first click expands; later clicks page.** In the panel, `+N more` now expands first and pages only once expanded. Today it always pages, which is how the to-do drawer's `+N more` worked before its Show less was added.
- **Same size cap as the to-do drawer.** The expanded window reuses `MAX_LOADED_ROWS` (20 rows including Show less), so the chat stays usable.
- **No new key.** The queue panel's expander had no key before, so Show less has none either.
