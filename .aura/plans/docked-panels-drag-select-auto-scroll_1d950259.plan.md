---
name: 'Docked panels: drag-select auto-scroll'
overview: 'Make a text selection in the to-do drawer and the queued-messages panel follow their rows as they scroll: a drag past their top or bottom auto-scrolls them, the wheel keeps the selection, and a drag in the queue only selects. Moving a queued entry by mouse stays possible from its icon column, which becomes the drag handle.'
created_at: 2026-12-05T21:26:23Z
author: d59503e64634522af98ad1d720cb07b7d520608b9f1e80ca178cca6631621b14
model: claude/claude-opus-5-5
machine: aura-rus492-d595
todos:
- id: branch
  content: git_start_task from current main (RUS489 landed)
  status: pending
- id: core
  content: Add app/dock_scroll.rs (DockList, DockView, ViewOwner), switch scroll_panel to scroll_view, extend drag_scroll.rs and dock_selection.rs (start_dock_selection with list, keep_or_clear, track_docked_selection, HeldClick::QueueEntry)
  status: pending
- id: remap
  content: Add Selection::remap_rows in selection.rs with a unit test
  status: pending
- id: drawer
  content: 'To-do drawer: record DockView in renderer (new view.rs), track before highlight, keep and rebase selection in scroll_todo_drawer'
  status: pending
- id: queue
  content: 'Queue: record DockView, text drag only selects (held click opens), icon-column drag handle (QueuePart::Handle) moves, wheel keeps selection'
  status: pending
- id: tests-tui
  content: Terminal tests in app/tests/dock_drag_scroll.rs; update queue drag tests to use the handle
  status: pending
- id: tests-desktop
  content: Desktop tests in shell/pointer/tests/dock_drag_scroll.rs
  status: pending
- id: docs
  content: Module docs, STYLEGUIDE selection paragraph, changelog.d entry
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, check_file_size.sh, then git_ship
  status: pending
---

# Docked panels: drag-select auto-scroll

Make a text selection in the to-do drawer and the queued-messages panel follow their rows as they scroll: a drag past their top or bottom auto-scrolls them, the wheel keeps the selection, and a drag in the queue only selects. Moving a queued entry by mouse stays possible from its icon column, which becomes the drag handle.

## Todos

- [ ] git_start_task from current main (RUS489 landed)
- [ ] Add app/dock_scroll.rs (DockList, DockView, ViewOwner), switch scroll_panel to scroll_view, extend drag_scroll.rs and dock_selection.rs (start_dock_selection with list, keep_or_clear, track_docked_selection, HeldClick::QueueEntry)
- [ ] Add Selection::remap_rows in selection.rs with a unit test
- [ ] To-do drawer: record DockView in renderer (new view.rs), track before highlight, keep and rebase selection in scroll_todo_drawer
- [ ] Queue: record DockView, text drag only selects (held click opens), icon-column drag handle (QueuePart::Handle) moves, wheel keeps selection
- [ ] Terminal tests in app/tests/dock_drag_scroll.rs; update queue drag tests to use the handle
- [ ] Desktop tests in shell/pointer/tests/dock_drag_scroll.rs
- [ ] Module docs, STYLEGUIDE selection paragraph, changelog.d entry
- [ ] fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## Where things stand

RUS489's work has landed on main (e715681c). Side and Record panels now track a selection through their *scroll views*: `drag_scroll.rs` keeps `SelectionState::scroll_panel: Option<Pane>`. Each frame, `track_selection` moves the selection to the view's top row, and while the pointer is held past an edge, `scroll_selection` scrolls the panel a step per tick. The docked rows under the chat don't take part. `start_dock_selection` makes a selection with `top = 0` and no owner, so nothing follows a scroll. `scroll_todo_drawer` and `wheel_queue` call `clear_docked_selection`, which is why the drawer drops its selection when it scrolls. The queue's `drag_queue_press` turns any drag that leaves the pressed entry's rows into a move.

Start with `git_start_task` so the branch is cut from the current main.

## Docked lists become scroll views

Add a module `app/dock_scroll.rs`. It holds:

- `DockList { TodoDrawer, Queue }`.
- `DockView { rows: Rect, starts: Vec<(u16, usize)> }`. Each pair is the screen row a drawn entry starts on and that entry's first row in the whole list, so `top()` is the list row shown at `rows.y` and `list_row(y)` maps a screen row to a list row.

Replace `scroll_panel: Option<Pane>` in `selection_state.rs` with `scroll_view: Option<ViewOwner>`, where `ViewOwner` is either `Panel(Pane)` or `Dock(DockList)`. `drag_scroll.rs` then handles both kinds:

- `scroll_views` returns the docked view for a `Dock` owner.
- `wheel_keeps_selection` takes the owner.
- `scroll_selection` gets two new arms: `scroll_todo_drawer(!up, rows)` for the drawer and `scroll_queue(±rows)` for the queue. The step counts entries, as the wheel does, capped by `SELECTION_SCROLL_MOST`.
- `track_selection` skips docked owners. The frame body moves into a shared helper that `track_docked_selection(list, buffer)` also calls.

The existing stuck detection, where a step that left `top` unchanged stops that way, covers lists that fit or are at their end.

`start_dock_selection` takes the `DockList` it is in. When `at` is inside that list's view, the selection's bounds become `view.rows`, its top becomes `view.top()`, and its owner becomes `Dock(list)`. Otherwise it keeps today's bounds with no owner. The status line still passes no list. `clear_docked_selection` becomes `keep_or_clear_docked_selection(list)`: it keeps a selection owned by that list, while its bounds are still the view, and clears anything else.

**Order inside a frame matters.** The docked rows draw after `render_chat_overlays` runs `track_selection`. So each docked renderer records its view, then calls `app.track_docked_selection(list, buffer)`, then `highlight_docked_selection`, all before `dock_band` copies the rows. That keeps the band, and with it the desktop, showing the selection on the scrolled rows.

## To-do drawer

- `renderer/todo_drawer`: when `draw_rows` finds the entries scroll (`scroll_rows` is Some), it builds the `DockView`. `rows` is the scroll rows. `starts` pairs each shown entry's drawn y with its list offset, a prefix sum of `Entry::rows(measure.columns)` (a history row counts its gap). Put the computation in a new `renderer/todo_drawer/view.rs`, because `mod.rs` is at 477 lines. `forget_rows` clears the view.
- `app/todo_drawer`: add a `view: Option<DockView>` field and a setter in a new `todo_drawer/view.rs`, because `mod.rs` is at 482 lines. `press_todo_body` passes `DockList::TodoDrawer`.
- `scroll_todo_drawer`: keep the selection instead of clearing it.
- **Picked view rebase.** The default view of a long list is *picked*: the item in progress, the rows after it and the "Finished to-dos" row, often with entries skipped in between. Its rows are not contiguous in the list, so before the first scroll turns it into a window, `scroll_todo_drawer` rebases a drawer selection. It maps the anchor, the head and the kept rows through `DockView::list_row`, using a new `Selection::remap_rows(map)` in `selection.rs`. After that every row is a true list row, and the windows that follow stay consistent. When the view is already contiguous, the rebase does nothing.

## Queued-messages panel

- `renderer/queue_panel`: record a `DockView` over all entries drawn. `rows` spans the first entry's top to the last entry's bottom, and `starts` is `(row.y, index * ITEM_ROWS)` from `queue_first_visible`. Record it with a setter before tracking and highlighting; today `set_queue_areas` runs after the highlight. A queue that fits still gets a view; it just never scrolls.
- **Text drag only selects.** A press on an entry's text calls `start_dock_selection(DockList::Queue, ...)` with a new `HeldClick::QueueEntry(id)` and creates no `QueuePress`. The drag then goes through the shared `drag_left` path, so it can cross entries and auto-scroll. The release either copies or, after a plain click, opens the entry through `finish_selection`. The entry stays lit because `queue_panel.hover` only changes on move, press or release. `wheel_queue` keeps the selection.
- **Drag handle (decision).** Moving entries by mouse is an intended feature (see the `queue_panel/mod.rs` docs), so it stays, from the entry's icon column: the inset, the `●` and its gap (`ROW_INSET + AURA_WIDTH + 1` columns) on both of the entry's rows.
  - `QueueRowArea` gets a `handle: Rect` and `QueuePart` gets `Handle`.
  - A press there creates today's `QueuePress` and starts no selection. A drag off the entry moves it with the drop rail, as before, and a click opens the entry.
  - Alt+Up/Down still move entries from the keyboard.
  - No glyph changes on hover: the desktop hover test forbids swapping a glyph.
  - `release_queue_row` loses its selection branch.
  - If `queue_panel/mod.rs` (489 lines) goes over 500, move the area and spot types into `queue_panel/areas.rs`.

## Tests (each fails on the old code)

Terminal tests go in a new `app/tests/dock_drag_scroll.rs`, registered in `app/tests/mod.rs`:

- The drawer with a long list in its picked view: press an item, hold the drag below the drawer for a few ticks (`scroll_selection` plus a draw). The drawer scrolls and the selection is kept. The copied text starts with the pressed item's words and holds the rows that scrolled in. Then hold above the drawer: it scrolls back. After the release, `selection_scrolling()` is false.
- The drawer's wheel keeps the selection, and the copy is the same text.
- The queue with more than five entries: the same drag past the bottom and then the top scrolls it and keeps the selection, and the queue order is unchanged.
- The queue: a drag from one entry's text onto another copies both and moves nothing. This inverts `queue_panel_tests/select.rs`' `a_drag_onto_another_entry_moves_it_and_copies_nothing`.
- The queue: a drag from the handle still moves the entry. Update `queue_panel_tests/mouse.rs` (`dragging_the_second_row_onto_the_first...`, `a_lost_release...`, `a_press_ends...`) and `renderer/queue_panel/tests/mod.rs` (around line 400) to press on the handle.

Desktop tests go in a new `aura-desktop/src/shell/pointer/tests/dock_drag_scroll.rs`:

- A long drawer: press an item, move the pointer well below it, `stage.pass(100ms)` a few times. The drawer scrolled, a selection is held, and the release copies it.
- The queue: a drag from one entry's text to another reorders nothing and copies the text.

## Docs and checks

- Update the module docs of `dock_selection.rs`, `drag_scroll.rs`, `queue_panel/mod.rs`, `queue_panel/mouse.rs` and `todo_drawer/mod.rs` and `scroll.rs`.
- Update the selection paragraph of `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (the drag handle, and the docked rows scrolling under a drag).
- Add `repos/aura-harness/changelog.d/docked-panels-drag-select-auto-scroll-rus492.md`.
- Run these from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`.
- Ship with `git_ship`.

## What could go wrong

- An entry's drawn line count must equal `Entry::rows`, or list rows drift. The drawer test checks this through the copied text after scrolling.
- At the desktop's tall pitch, the drawer's grid has spare rows under its last line. The pointer below the band maps to the panel under it, so the edge is still detected; the desktop test confirms it.
- When a selection starts on a list that fits, `selection_scrolling` is true for one tick before the stuck check stops it, as with the side panels.
