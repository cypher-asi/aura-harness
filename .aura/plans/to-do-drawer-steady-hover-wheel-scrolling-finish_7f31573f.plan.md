---
name: 'To-do drawer: steady hover, wheel scrolling, Finished opens'
overview: Fix three bugs in the TO-DO drawer under the chat, in the terminal UI and the desktop. Hovering a row must not move its text. The wheel and Alt+PgUp/PgDn must scroll the drawer whenever it holds more than fits. Clicking "Finished to-dos" must open the finished list even when the finished entries are merges, and that list must scroll the same way.
created_at: 2026-12-05T04:03:55Z
author: 8a95f1eb53cb1afc7cb7e1d8f193d160c0877ec4dc7caa382cbb6904ea6d81f2
model: claude/claude-opus-5-5
machine: aura-rus442-8a95
todos:
- id: repro-hover
  content: Write terminal and desktop tests comparing a hovered drawer row with the same row unhovered; find the shift
  status: pending
- id: fix-hover
  content: Fix the hover shift where the failing test points (fill only, no layout change)
  status: pending
- id: history-open
  content: toggle_todo_history opens for ended merges; history scroll starts at the row's real index (one helper)
  status: pending
- id: wheel-default
  content: fit_drawer scrolls whenever entries are left out; scrolled flag + scroll.rs for wheel/page; reset in reset_todo_paging
  status: pending
- id: tests
  content: Add scrolling.rs and history-with-merges tests; update existing expectations
  status: pending
- id: docs
  content: Update module docs, design-system.md line and changelog.d fragment
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, aura-ui-terminal and aura-desktop tests, file-size check; git_ship
  status: pending
---

# To-do drawer: steady hover, wheel scrolling, Finished opens

Fix three bugs in the TO-DO drawer under the chat, in the terminal UI and the desktop. Hovering a row must not move its text. The wheel and Alt+PgUp/PgDn must scroll the drawer whenever it holds more than fits. Clicking "Finished to-dos" must open the finished list even when the finished entries are merges, and that list must scroll the same way.

## Todos

- [ ] Write terminal and desktop tests comparing a hovered drawer row with the same row unhovered; find the shift
- [ ] Fix the hover shift where the failing test points (fill only, no layout change)
- [ ] toggle_todo_history opens for ended merges; history scroll starts at the row's real index (one helper)
- [ ] fit_drawer scrolls whenever entries are left out; scrolled flag + scroll.rs for wheel/page; reset in reset_todo_paging
- [ ] Add scrolling.rs and history-with-merges tests; update existing expectations
- [ ] Update module docs, design-system.md line and changelog.d fragment
- [ ] Run fmt, clippy -D warnings, aura-ui-terminal and aura-desktop tests, file-size check; git_ship

<!-- end of generated header: edit below -->

## How the drawer works today

The drawer lives in `crates/ui/aura-ui-terminal`. Its rendering is in `src/renderer/todo_drawer/` (`mod.rs`, `rows.rs`, `rows/fit.rs`, `rows/pick.rs`) and its state and mouse handling are in `src/app/todo_drawer/` (`mod.rs`, `paging.rs`). The desktop paints the same cells through `crates/surface/aura-desktop/src/paint/` (`bands.rs`, `brush/`, `bleed.rs`). The desktop sets content text in a proportional face and stretches the drawer's rows to the two-line list pitch.

- **Scrolling.** The default view picks which entries to show (`rows::pick`): the item in progress first, then the history row, then the rest. `fit_drawer` reports `scrolls` only when the history is open (`history_start`) or pages are loaded. `scroll_rows` stays `None` otherwise, so the wheel over a full drawer (`todo_drawer_mouse`), `Alt+PgUp`/`PgDn` (`page_todo_drawer`) and the wheel-gesture target (`wheel_gesture.rs`) all do nothing. The only way to see more is to click `+N more`.
- **Finished to-dos.** The history row counts closed items plus ended merges (`history_line`), and `entries` shows it whenever either is non-empty. `toggle_todo_history` returns early unless `hud.todos` has a closed item. In a channel whose finished entries are landed merges (a busy channel lands dozens a day, `MERGE_HISTORY` is 24h), a click on `Finished to-dos  96` therefore does nothing. The `history_scroll` it sets is also the count of open todos, which ignores open merges placed before the history row, so the window can open above the row.
- **Hover.** A lit item is drawn as a `Paragraph` with a `surface_hover` background (`Drawn::entry`). In the terminal buffer the symbols don't change. I haven't found the shift by reading the code, so the build reproduces it first (below).

## Fix 1: the hover never moves the text

Reproduce the shift before changing anything, with two tests that compare a hovered row with the same row unhovered:

- A terminal test in `renderer/todo_drawer/tests/` that renders the drawer twice (pointer off, then on an item whose member opens; also a wrapped item, a merge, the history row and the header). It asserts every cell's symbol, and the content-run columns (`App::content_runs`), are the same; only the background may differ.
- A desktop test next to `shell/pointer/tests/todo_hover.rs`, built on `channel_with_todos`, that reads the frame's glyph quads in the item's pixel rows hovered and unhovered and asserts the same x and y for each glyph.

The fix goes where the failing test points. These are the suspects, checked in this order:

1. The brush drops a content run to the monospace grid when its cells don't share one background (`grid_content`). The proportional text then jumps to cell positions.
2. `room_after` or the ellipsis cut changes with the fill.
3. Band rows are marked covered (`ListBand::cover`) when something after the dock rewrites the lit cells. Covered cells are painted unstretched at a grid row's height.
4. The row cache (`piece_quads`/`TallRows`) keys a lit row differently.

Whatever the cause, the fix only changes the fill, never the layout. If it is in the desktop brush, it applies to every list row, and its test stays in the desktop crate. If the queue panel's rows (`queue_panel/mod.rs`, which share `list_drawer::draw_item`) shift the same way, the same test covers them and the same fix applies.

## Fix 2: the wheel scrolls whenever entries are left out

- In `rows/fit.rs`, `fit_drawer`'s default view reports `scrolls` whenever entries are left out, not only with the history open. `draw_rows` then records `scroll_rows`, so the wheel, the wheel-gesture target and `Alt+PgUp`/`PgDn` all take the drawer.
- Add a `scrolled` flag to `TodoDrawer`. The first wheel notch (or page key) in the picked view sets it, and starts the window at the first entry the picked view drew (`drawn.first`, already recorded as `history_scroll` by `note_window`). While it is set, `history_start` returns the scroll position, so `fit` uses the contiguous `scrolled` window in the same room (`MAX_TODO_ROWS`). The header's `+N more` keeps counting the active entries out of view, so the fit invariant still holds.
- Put the wheel and page handling in one method in a new `app/todo_drawer/scroll.rs` (step ±1 for the wheel, ±page for the keys; it clears the docked selection). `app/todo_drawer/mod.rs` is at 457 lines, so this keeps it under 500. `reset_todo_paging` clears `scrolled`, so folding, `less`, another agent's list, or a list that fits again all go back to the picked view.
- The drawer's height stays as it is: `todo_drawer::height` and the layout in `renderer/mod.rs` don't change. The existing `todo_drawer_height_held` keeps the top edge still through a gesture. If the build does have to touch `height` or `chat_column_rows`, message RUS443 first, because they are fixing the chat input's growth in that layout.
- Not in scope: a drag scrollbar. The drawers and the QUEUE panel have none, and the drawer scrolls the way QUEUE does (wheel, touchpad gesture, keys). This is noted as a decision in the changelog.

## Fix 3: "Finished to-dos" opens and scrolls

- `toggle_todo_history` opens whenever there is anything under the history row: a closed item or an ended merge (`todo_merges` with `!merge_is_open`), which is the same condition `entries` uses to draw the row. `Alt+H` and `/todos history` get this for free.
- The history's starting scroll is the row's own index: the open items listed (capped by `todo_loaded`) plus the open merges. Factor this into one helper used by `toggle_todo_history` and `reset_todo_paging`.
- With fix 2, the opened history scrolls like the rest. That already worked once the history was open and longer than the room; the test now covers it with 96 entries.

## Tests

- Renderer tests in a new `renderer/todo_drawer/tests/scrolling.rs`, registered in `tests.rs`:
  - A drawer with 30 open items scrolls one entry per wheel notch over its rows, and Alt+PgDn scrolls a page.
  - `+N more` always equals the active entries out of view, and scrolling back up to the top shows the first entry.
  - Folding the drawer resets the view.
- History tests, in the same file or in `renderer/tests/todo_drawer_merges.rs`:
  - With 96 landed merges and no closed item, a click on `Finished to-dos  96` opens the history and shows its first rows.
  - With open merges ahead of the history row, the opened window starts at the row.
  - The wheel then scrolls through the 96.
- The two hover tests from fix 1.
- Run the existing `todo_drawer` tests, `app/tests/channel_todo_drawer_agents.rs`, and the desktop `drawer_columns`/`todo_hover`/`todo_rows_open_agent` tests, and update any expectation that assumed the default view never scrolls.

## Docs, changelog, checks

- Update the module docs in `renderer/todo_drawer/mod.rs` and `app/todo_drawer/mod.rs`: the wheel scrolls whenever entries are left out, and the history opens for merges too.
- Add a line to `docs/design-system.md` near the list-drawer bullets: a row's hover fill never moves its text.
- Add `repos/aura-harness/changelog.d/todo-queue-hover-shift-and-scrolling-rus442.md`.
- From `repos/aura-harness`, run:
  - `cargo fmt`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test -p aura-ui-terminal`
  - `cargo test -p aura-desktop`
  - `bash scripts/check_file_size.sh`
- Then ship with `git_ship`.

## Decisions

- **Scroll model.** The default view stays the picked view until the user scrolls. Then it becomes a contiguous window in the same room. It does not grow to the expanded size the way `+N more` does, so the wheel never resizes the drawer under the pointer.
- **Scroll inputs.** The wheel, touchpad gesture and `Alt+PgUp`/`PgDn`, matching QUEUE. No scrollbar.
- **Finished row.** "Finished" means anything under the history row, closed items and ended merges alike.
