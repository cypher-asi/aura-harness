---
name: Text selection in the input section, TO-DO and QUEUE
overview: Let a drag select and copy text in the to-do drawer, the queued-messages panel and the status line under the input, with the same grid selection the chat and side panels use. A plain click on an item still does what it does today, now when the button comes up, and a drag never fires it.
created_at: 2026-12-05T00:50:56Z
author: 8647a8971d31978b2f456898ced6c8757c1ecb2bb2e7d9dff5734b85d80bf74a
model: claude/claude-opus-5-5
machine: aura-rus408-8647
todos:
- id: core
  content: Add app/dock_selection.rs (DockClick, start/end/finish, highlight, status line) and SelectionState fields; move finish_selection out of mouse.rs
  status: pending
- id: todo
  content: 'TO-DO drawer: body rect, todo_drawer/press.rs press_todo_body/open_todo_hit, click on release, wheel clears, renderer highlight before dock'
  status: pending
- id: queue
  content: 'QUEUE: QueuePress keeps entry rows, select within entry, reorder when leaving it, copy vs open on release, renderer highlight before dock'
  status: pending
- id: status
  content: 'Status line: record footer row, status_line_mouse in mouse_on_chrome, highlight after render_footer; right click text menu over docked text'
  status: pending
- id: tests
  content: Add TUI tests (dock_selection.rs, queue_panel_tests/select.rs) and desktop test dock_select.rs; fix tests that pressed without releasing
  status: pending
- id: docs
  content: Update STYLEGUIDE, docs/cli.md, docs/running.md, module docs; add changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check; git_ship
  status: pending
---

# Text selection in the input section, TO-DO and QUEUE

Let a drag select and copy text in the to-do drawer, the queued-messages panel and the status line under the input, with the same grid selection the chat and side panels use. A plain click on an item still does what it does today, now when the button comes up, and a drag never fires it.

## Todos

- [ ] Add app/dock_selection.rs (DockClick, start/end/finish, highlight, status line) and SelectionState fields; move finish_selection out of mouse.rs
- [ ] TO-DO drawer: body rect, todo_drawer/press.rs press_todo_body/open_todo_hit, click on release, wheel clears, renderer highlight before dock
- [ ] QUEUE: QueuePress keeps entry rows, select within entry, reorder when leaving it, copy vs open on release, renderer highlight before dock
- [ ] Status line: record footer row, status_line_mouse in mouse_on_chrome, highlight after render_footer; right click text menu over docked text
- [ ] Add TUI tests (dock_selection.rs, queue_panel_tests/select.rs) and desktop test dock_select.rs; fix tests that pressed without releasing
- [ ] Update STYLEGUIDE, docs/cli.md, docs/running.md, module docs; add changelog fragment
- [ ] Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check; git_ship

<!-- end of generated header: edit below -->

## How it works today

All of this lives in the terminal UI (`crates/ui/aura-ui-terminal`), which the desktop runs cell by cell. The desktop's `shell/pointer/mod.rs` turns grid presses, drags and releases into crossterm mouse events for `App::handle_mouse`. The native chat body has its own selection. The rows under it (plan bar, TO-DO drawer, bench panel, QUEUE panel, input, status line) are drawn on the grid.

The grid selection is `app/selection.rs` (`Selection`, held in `SelectionState` in `app/selection_state.rs`). A press starts it, `drag_left` extends it, `release_left` → `finish_selection` copies it (`copy_requested`, then `take_copy_text` after the next frame), and `renderer::render_chat_overlays` highlights it with `select_cell`. A press that selects nothing falls through as a click on release, which is how chat links already work.

The rows under the chat never start a selection:

- `todo_drawer_mouse` (`app/todo_drawer/mod.rs`) runs `click_todo_item` on the press, which opens the item's agent or the merge runner straight away.
- `queue_mouse` (`app/queue_panel/mouse.rs`) records a `QueuePress` on an entry's text. On release it opens the entry. If the pointer left the press's screen row, it reorders instead (a documented feature: "Drag a row up or down to reorder the queue").
- A press on the status line (the footer, `hud::render_footer`) goes nowhere.

The drawers are drawn after `render_chat_overlays`, so a highlight there would be painted over. At the desktop's taller list pitch, each drawer copies its cells into a `ListBand` in `dock_band`. Anything changed after that copy reads as "covered" and gets painted unstretched on top. So the highlight has to go on **after the drawer draws and before `dock_band`**.

## The shape of the change

One new module, `app/dock_selection.rs`, holds the selection for "the rows docked under the chat". It reuses `Selection`, `select_cell`, the copy path and the "Copied N characters" notice.

- `SelectionState` gains `docked: bool` (the selection lives in a drawer or the status line) and `dock_click: Option<DockClick>` (what a press released without a drag does). `clear()` resets both. `new_selection` in `drag_scroll.rs` also resets both, so a later chat selection is never mistaken for a docked one.
- `DockClick` is an enum with one variant for now, `TodoItem(TodoHit)`.
- `start_dock_selection(bounds, at, click)` clears the old selection and the input's Ctrl+A selection, then starts a `Selection` in `bounds` with `selecting` set, `docked = true` and the pending click. After that, the existing `drag_left` extends it with no changes.
- `end_selection_at(at) -> bool` holds the logic now inline in `finish_selection`: extend to `at`, request a copy and return true if text was taken, or drop the selection and return false.
- `finish_selection` moves here from `mouse.rs`, which is at 499 lines. It takes `dock_click` first. If text was selected, it copies and nothing is clicked. Otherwise it runs the pending `TodoItem` click. For a docked selection with no click (the status line), it does nothing. Everything else keeps today's link and activity fallback.
- `highlight_docked_selection(buffer, area, theme)` highlights the selection only when it is docked and its bounds lie inside `area`. `render_chat_overlays` skips docked selections.
- `set_status_line(Option<Rect>)` records the footer row in a new `PanelAreas::status_line`. `status_line_mouse(kind, column, row)` starts a docked selection with no click on a left press there. It is wired into `mouse_on_chrome` after the bench panel. The approval button, placement switch and context ring are taken earlier, so they still act on press.
- `dock_text_at(column, row)` lets `right_click` (`context_menu/text.rs`) open the chat's text menu (Copy) over the drawers and the status line, as it does over the chat.

## TO-DO drawer

- Add `body: Option<Rect>` to `TodoDrawer`. The renderer sets it to the drawer's inner rect in `renderer/todo_drawer/mod.rs::render`, and to `None` on the early return.
- New child module `app/todo_drawer/press.rs`:
  - `set_todo_drawer_body`.
  - `press_todo_body(column, row) -> bool`: a press inside the body that missed the header and its buttons starts a docked selection over the body, with `DockClick::TodoItem(hit)` when it landed on an item or merge.
  - `open_todo_hit(hit)`: the body of today's `click_todo_item`.
- `todo_drawer_mouse` calls `press_todo_body` where it called `click_todo_item`, and `click_todo_item` goes away.
- The header, `+N more`/`less`, the history row and maximize still act on press. They are controls, as copy buttons and fold headings are elsewhere, and the desktop's chevron fold animation follows the press.
- The drawer's wheel branch clears a docked selection, so the highlight never sits on rows scrolled under it.
- In the renderer, call `app.highlight_docked_selection(frame.buffer_mut(), inner, theme)` just before each of the two `dock(...)` calls.

## QUEUE panel

- `QueuePress` keeps the entry's rows (`rows: Rect`) instead of the screen row it went down on. `moved` becomes "the pointer left the entry's rows". A drag inside one entry (headline and detail row) selects text, and leaving the entry reorders as today.
- `click_queue_spot` and `press_queue_row` take the column too. A press on `QueuePart::Body` records the press and calls `start_dock_selection(entry_rows, at, None)`. Send Now, ✎, ✕, the header, `+N more` and `Show less` still act on press.
- The `Drag` branch:
  - While not moved and inside the entry: extend the selection, and keep `queue_panel.hover` on the entry so its actions and truncation don't jump mid-drag.
  - Once moved: clear the selection and drag as today.
- The `Up` branch takes `select.selecting`, then:
  - If moved, it moves the entry.
  - Else if `end_selection_at` took text, it copies and nothing opens.
  - Else it opens the entry (`open_queued`).
- `wheel_queue` clears a docked selection. `queue_text_at(column, row)` (header, entry rows or `Show less`) goes in `queue_panel/mouse.rs` for `dock_text_at`.
- In `renderer/queue_panel/mod.rs::render`, call `highlight_docked_selection` with `inner` just before `dock(...)`.

## Status line

In `renderer::render_below_chat`, right after `hud::render_footer`, call `app.set_status_line(...)` with the footer's row and then `highlight_docked_selection` on it. This runs before the notice is drawn. The input box's own text is untouched, so typing, Ctrl+A and the input's editing selection behave as before.

## Decisions

- Text selection covers the TO-DO drawer's body, each QUEUE entry and the status line. The plan bar and bench panel keep acting on press. They are single clickable rows above the drawers, and widening the change to them was not asked for.
- In QUEUE, dragging an entry up or down still reorders it (documented in `docs/cli.md`). Selection stays inside the entry the press started on, both of its rows. A selection across several entries is not offered.
- A to-do item or merge now opens when the button comes up rather than on the press. That is what makes "a drag never fires the click" possible, and it matches chat links and queue entries.
- A press that moves to another cell counts as a drag, the rule the grid selection already uses everywhere. The desktop maps band rows back to cells (`cell_in_bands`), so this holds at the taller pitch too.

## Tests

All tests are deterministic: fixed TestBackend sizes, with no sleeps.

- `app/tests/dock_selection.rs`, registered in `app/tests/mod.rs`, using the channel helpers from `channel_member_chat` (`app_in_channel_with_events`, `switch_request`) and a local `draw -> Buffer`:
  - A drag across a to-do item's text copies exactly those words and opens no agent.
  - A press alone opens nothing; the release in place opens the member.
  - A plain click copies nothing.
  - After a drag the selected drawer cells carry `REVERSED` in the text-selection colours and the rest don't.
  - At a tall `ListPitch` the drawer's band copy holds the highlight and `!band.is_covered(..)` for those cells.
  - A drag on the status line copies its text, and a click there selects and opens nothing.
- `app/queue_panel_tests/select.rs`, registered in its `mod.rs`:
  - A drag along an entry's headline copies it with no open, no `UiEvent` and the order unchanged.
  - A drag from headline to detail row copies both lines and doesn't move the entry.
  - A drag onto another entry still reorders and copies nothing.
  - The existing click test keeps covering the plain click.
- `aura-desktop` `shell/pointer/tests/dock_select.rs`, registered in that `tests/mod.rs`: with `channel_with_todos()`, a `Stage::drag` across `Chore 0` yields `[Effect::Copy("Chore 0")]`, keeps `a1` on screen and shows the cells selected. The existing `todo_rows_open_agent` test keeps covering the click.
- Existing tests that press a to-do item without releasing it will now need the release. Fix them as they show up.

## Docs and changelog

- `STYLEGUIDE.md`:
  - Add a **Selecting text** bullet next to "Selecting past an edge", listing the chat, the side and Record panels, the merge modal's body, the TO-DO drawer, QUEUE entries and the status line, with the click-on-release rule.
  - Update the **Queued panel** and **To-do drawer** click sentences and the **Footer** bullet.
- `docs/cli.md`: the queued-messages paragraph.
- `docs/running.md`: the desktop's "Drag to select text in a panel" line.
- Module docs of `app/todo_drawer/mod.rs` and `app/queue_panel/mod.rs`.
- New fragment `repos/aura-harness/changelog.d/text-selection-in-input-to-do-and-queue-rus408.md`.

## Checks and shipping

Work on the current branch `aura/text-selection-in-input-to-do-and-queue-rus408`. From `repos/aura-harness`, run:

- `cargo fmt --all`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh` (keep `mouse.rs` and the near-500-line files under the limit)

Then `git_ship`. RUS405, RUS406 and RUS407 are editing nearby (chat spacing, the status line's text, the image preview). Resolve any conflict the queue names on this branch.
