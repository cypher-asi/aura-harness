---
name: Draggable scrollbars on every panel (QUEUE like the chat)
overview: Only the chat panel's scrollbar is registered for the pointer today; every side-panel scrollbar (QUEUE, TASKS, FILES, MEMBERS, the Record panel, the agents panel) is drawn but never hit-tested, so a press on it falls through to the entry card or starts a selection. Generalize the chat's scrollbar grab into a shared one that every panel body records, map a dragged thumb to each tab's own scroll unit, and test QUEUE and every other tab.
created_at: 2026-12-05T00:53:48Z
author: 9d5d6137d0e4068fa1ad1efe635ab43ed843f5af6caf3c706d9c6e69693c4eed
model: claude/claude-opus-5-5
machine: aura-rus412-9d5d
todos:
- id: branch
  content: Start the task branch with git_start_task (panel-scrollbars-drag).
  status: pending
- id: split
  content: Split app/scrollbar.rs into scrollbar/{mod,area,panel,tests}.rs with no behavior change.
  status: pending
- id: shared-bar
  content: Add ScrollTarget::Panel(PaneTab), first_unit, panel_scrollbars, per-bar track cells, trimming, grab/drag over all bars and a redraw counter in handle_mouse.
  status: pending
- id: units
  content: Add App::unit_at_line (exhaustive per tab) and App::scroll_panel_units, moving the wheel's signum for QUEUE/HISTORY/MEMBERS to its call site.
  status: pending
- id: renderer
  content: Record panel bars from Body draw_list/draw_rows/draw_doc/draw/draw_document (tab passed in) and clear them at frame start.
  status: pending
- id: desktop-edge
  content: Narrow the desktop's east resize band to 2 px on rows where the pointer is on a scrollbar.
  status: pending
- id: tests
  content: Add the QUEUE drag test, the every-tab scrollbar drag test and the desktop QUEUE drag test.
  status: pending
- id: docs-ship
  content: Update module docs, STYLEGUIDE and changelog.d; run fmt, clippy, tests and file-size check; git_ship.
  status: pending
---

# Draggable scrollbars on every panel (QUEUE like the chat)

Only the chat panel's scrollbar is registered for the pointer today; every side-panel scrollbar (QUEUE, TASKS, FILES, MEMBERS, the Record panel, the agents panel) is drawn but never hit-tested, so a press on it falls through to the entry card or starts a selection. Generalize the chat's scrollbar grab into a shared one that every panel body records, map a dragged thumb to each tab's own scroll unit, and test QUEUE and every other tab.

## Todos

- [ ] Start the task branch with git_start_task (panel-scrollbars-drag).
- [ ] Split app/scrollbar.rs into scrollbar/{mod,area,panel,tests}.rs with no behavior change.
- [ ] Add ScrollTarget::Panel(PaneTab), first_unit, panel_scrollbars, per-bar track cells, trimming, grab/drag over all bars and a redraw counter in handle_mouse.
- [ ] Add App::unit_at_line (exhaustive per tab) and App::scroll_panel_units, moving the wheel's signum for QUEUE/HISTORY/MEMBERS to its call site.
- [ ] Record panel bars from Body draw_list/draw_rows/draw_doc/draw/draw_document (tab passed in) and clear them at frame start.
- [ ] Narrow the desktop's east resize band to 2 px on rows where the pointer is on a scrollbar.
- [ ] Add the QUEUE drag test, the every-tab scrollbar drag test and the desktop QUEUE drag test.
- [ ] Update module docs, STYLEGUIDE and changelog.d; run fmt, clippy, tests and file-size check; git_ship.

<!-- end of generated header: edit below -->

## Why QUEUE is different

The pointer can only grab a scrollbar the renderer records for it. Today only the chat panel records one: `render_chat_scroll` and the detail view call `App::set_chat_scrollbar`, which fills `areas.scrollbar`. `App::scrollbar_mouse` in `crates/ui/aura-ui-terminal/src/app/scrollbar.rs` then grabs a left press on that track (plus up to `REACH` blank columns left of it), moves the view on drag and lets go on release.

The side panels draw their scrollbars through `renderer::chrome::Body` (`draw`, `draw_list`, `draw_rows`, `draw_doc` call `render_scrollbar`), but nothing records them. A press on QUEUE's track misses `scrollbar_mouse` and lands in `press_panel`. That starts a text selection and calls `click_channel_queue`, so the four-row entry card under the pointer takes the press: it is highlighted and opened over the chat. A drag only extends the selection. TASKS, FILES, MEMBERS, the Record panel and the agents panel behave the same way. The "TO-DO" scroll the user can drag is the chat panel's scrollbar. The to-do drawer sits in the chat column, and the drawer itself has no scrollbar.

The desktop window makes it worse for the right column. That column's right border is the grid's last column, and the window's 6 px east resize band (`EDGE` in `shell/pointer/mod.rs`) covers most of that cell. So half the thumb starts a window resize instead.

## The fix: one shared scrollbar grab

Every scrollbar a panel body draws is recorded the same way the chat's is, and one grab and drag path serves them all.

- **Targets.** `ScrollTarget` gains `Panel(PaneTab)`. A drag that finds the panel showing another tab lets go, as a vanished chat bar does now.
- **First row in the tab's own units.** `ScrollbarArea` gains `first_unit`: the first row on screen in the units the tab's own scroll counts. That is a list row for most lists, a day heading or merge for QUEUE, a task row for TASKS, and a line for documents. The struct stays `Copy`.
- **Recording.** `areas.panel_scrollbars` holds this frame's panel bars. `select.scrollbar_cells` becomes one cell run per recorded bar, keyed by target. `trim_covered_scrollbar` trims every bar, so a context menu or the notice over the bottom of the right column keeps its rows. `on_scrollbar`, `grab_scrollbar` and `drag_scrollbar` look at the chat bar first, then the panel bars. The chat keeps `areas.scrollbar`, so its tests and the desktop's `over_chat` are unchanged.
- **Reach for panel bars.** The margin is `ROW_INSET` (1). A list row always leaves that column blank before the right border, so the track and the column beside it both grab. This matters most in the desktop's right column.
- **Redraws.** `handle_mouse` compares a scrollbar-moves counter that every applied panel drag bumps. Otherwise a drag that scrolled a side panel would report "nothing changed", and the desktop would not repaint.

`app/scrollbar.rs` is already 431 lines, so it becomes `app/scrollbar/mod.rs` (grab, drag, release), `area.rs` (the thumb math and its current tests), `panel.rs` (panel bars and unit mapping) and `tests.rs`. Each file stays under 500 lines.

## Mapping a dragged thumb to each tab

The thumb math stays in lines: `first_at(top)` gives the target first line `F`. A new `App::unit_at_line(tab, F)` turns that into the tab's own unit. It matches on `PaneTab` with no catch-all arm, so a new tab does not build until it says how it scrolls. Most tabs map a line to itself. These tabs convert, each with the helpers its hit-testing already uses:

- **QUEUE:** `days::row_at_line(&channel_queue_rows(), QUEUE_ROWS, (0, F))`.
- **HISTORY:** `days::row_at_line` over `channel_history_rows` with `HISTORY_ROWS`.
- **TASKS:** walk `task_list().rows()` with `lines_of`.
- **Channel MEMBERS:** walk `shown_channel_members()` with `channel_member_span`.
- **MEMORY:** `MEMORY_ROWS` per memory, or lines while its history is shown.
- **BENCH:** `BENCH_ROWS` per row.

The drag then scrolls by `target_unit - bar.first_unit` through `App::scroll_panel_units(pane, delta)`. That is the wheel's own path (`wheel_panel_rows`), so the list detaches from its highlight exactly as the wheel does and no highlight moves. QUEUE, HISTORY and channel MEMBERS currently take only `delta.signum()` inside the wheel path. That signum moves out to the wheel's call site, so a drag can move many rows at once while a wheel notch still moves one entry. After applying, the stored bar's `first` and `first_unit` are updated to the target, so several drag events before the next frame do not double-count. At either end of the track the thumb shows that end exactly, as the chat's does.

## Renderer changes

`Body::draw_list`, `draw_rows` and `draw_doc` already know their `PaneTab`. They call a new `App::note_panel_scrollbar` right after `render_scrollbar`, passing `list.first` (or the document's first line) as `first_unit`. `Body::draw` and `Body::draw_document` take the tab too, as `Option<PaneTab>`:

- QUEUE's list passes its first row (`at.start`).
- MEMORY's history passes its tab.
- The Profile and Settings area list (`renderer/shell`) passes `None`. That list follows its selection and has no scroll to drag.

Bars recorded for the chat pane are skipped, because the chat keeps its own. `render()` clears the panel bars at the start of each frame, next to `clear_list_bands`.

## Desktop: the right edge yields to a scrollbar

**Decision:** on a row where the TUI reports `on_scrollbar` for the cell under the pointer, the east resize band narrows from `EDGE` to 2 px. The thumb and its reach column then drag the list, and the window still resizes from its outermost pixels and everywhere else along the edge. This lives in `Shell::pointer_moved`, where `pointer.edge` is computed. Nothing else in the desktop changes: side-panel presses already reach `handle_mouse` cell by cell.

## Tests

- **QUEUE (the requested test).** Add `app/tests/panel_scrollbar.rs` (registered in `app/tests/mod.rs`). It opens a channel on QUEUE with 40 merges and draws. It presses the thumb on QUEUE's track and drags it to the bottom, then checks that:
  - the panel scrolled: the drawn bar's `first` equals `last`, the oldest merge's branch is on screen and the newest is not;
  - no selection started, no entry was opened over the chat, and the highlighted entry did not change;
  - a press on the column left of the track grabs it too, and a press on the track away from the thumb jumps it there.
- **Every other tab.** Add `app/tests/scrollbar_every_list.rs`, reusing `wheel_every_list`'s `app`, `fill_agents`, `fill_records` and `fill_side`, over every tab of every panel, with a channel open and without. For each list that overflows, it first wheels well past the end and draws. Then it presses the track's top row (expecting first line 0), drags to the bottom row (expecting `last`), and drags to the middle row (expecting the redrawn thumb on that row, give or take one). It also checks that no highlight moved and nothing opened. Failures are named together, as `check_all` does.
- **Desktop.** Add `shell/pointer/tests/queue_scrollbar.rs`, using `channel_queue_stage` with many merges. With the pointer over QUEUE's track, the cursor is not a resize cursor. A drag from the thumb to the bottom shows the oldest merge, selects nothing and returns no effects.
- **Existing tests.** The chat scrollbar tests (`app/tests/chat_scrollbar.rs`, desktop `tests/chat.rs`), `wheel_every_list` and the `scrollbar` math tests must still pass unchanged.

## Docs and shipping

- Update the module docs in `app/scrollbar/mod.rs`, `app/mouse.rs` (`handle_mouse`) and `selection_state.rs` from "the chat panel's scrollbar" to every panel's.
- Add a line to `STYLEGUIDE.md`'s panel body section (around line 686): every panel's scrollbar drags like the chat's.
- Write `repos/aura-harness/changelog.d/<branch-last-part>.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. Then ship.

## What could go wrong

- **Tab state not clamped back.** A tab whose scroll state is not written back after the frame clamps it would make relative steps drift. The every-tab test wheels past the end before dragging, to catch exactly that. The fix there is to store `place()`'s result, as QUEUE does.
- **Overlays.** Something drawn over a panel's track later in the frame (a menu, the notice) trims those rows from the bar. Restyled border cells that a selection highlight touches could also trim it, but selections stay inside a panel's rows, which exclude the border.
