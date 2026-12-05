---
name: To-do drawer and QUEUE at the standard list pitch, with header hover
overview: Draw the to-do drawer and the chat column's QUEUE panel as docked list bands at the desktop's list pitch (single-line headings, two-line item lines), and give their fold headers ("TO-DO", "Finished to-dos", "QUEUE", "Show less") the standard surface_hover row fill under the pointer. Terminal layout stays exactly as it is.
created_at: 2026-12-04T17:48:03Z
author: 456121fbde19e7fdbe3160bb4120267ac8c4ebb014154bd267712fc726925b3b
model: claude/claude-opus-5-5
machine: aura-rus367-4561
todos:
- id: pitch
  content: Add DockPitch in renderer/list_drawer/pitch.rs and App::list_pitch plus App::dock_band in app/list_bands/dock.rs
  status: pending
- id: todo-fit
  content: Move todo fitting into rows/fit.rs with a Measure (columns + pitch) and Entry::units
  status: pending
- id: todo-band
  content: Size, draw and record the to-do drawer as a docked band (height, room, draw_rows, dock_band)
  status: pending
- id: queue-band
  content: Split queue_panel actions into actions.rs; size, draw and record QUEUE as a docked band
  status: pending
- id: hover
  content: 'Header hover fill: Header.hovered, todo header_hovered/history_hovered, QUEUE header and Show less fill'
  status: pending
- id: tests
  content: Add terminal tests for bands, heights and hover; update rows/tests.rs; fix aura-desktop tests
  status: pending
- id: docs
  content: Update STYLEGUIDE.md and module docs; add changelog fragment
  status: pending
- id: ship
  content: Run fmt, clippy -D warnings, tests and file-size script; git_ship
  status: pending
---

# To-do drawer and QUEUE at the standard list pitch, with header hover

Draw the to-do drawer and the chat column's QUEUE panel as docked list bands at the desktop's list pitch (single-line headings, two-line item lines), and give their fold headers ("TO-DO", "Finished to-dos", "QUEUE", "Show less") the standard surface_hover row fill under the pointer. Terminal layout stays exactly as it is.

## Todos

- [ ] Add DockPitch in renderer/list_drawer/pitch.rs and App::list_pitch plus App::dock_band in app/list_bands/dock.rs
- [ ] Move todo fitting into rows/fit.rs with a Measure (columns + pitch) and Entry::units
- [ ] Size, draw and record the to-do drawer as a docked band (height, room, draw_rows, dock_band)
- [ ] Split queue_panel actions into actions.rs; size, draw and record QUEUE as a docked band
- [ ] Header hover fill: Header.hovered, todo header_hovered/history_hovered, QUEUE header and Show less fill
- [ ] Add terminal tests for bands, heights and hover; update rows/tests.rs; fix aura-desktop tests
- [ ] Update STYLEGUIDE.md and module docs; add changelog fragment
- [ ] Run fmt, clippy -D warnings, tests and file-size script; git_ship

<!-- end of generated header: edit below -->

## Why the rows look different today

The desktop draws lists at a looser pitch than the grid. Each list asks for its rows through `App::list_rows` or `App::list_items` in `crates/ui/aura-ui-terminal/src/app/list_bands.rs`. Those calls record a `ListBand`, and `aura-desktop/src/paint/bands.rs` paints the band's rows stretched: a single-line row or heading is `ListPitch::tall(1)` (1.5 grid rows, 27 px at 14 pt), and each line of a two-line item is `tall(2)` (1.25 rows, 23 px). The text keeps the grid font, centred in the taller row.

The to-do drawer (`renderer/todo_drawer`) and the queued-messages panel (`renderer/queue_panel`, the QUEUE drawer above the input) record no band. The STYLEGUIDE says so outright ("QUEUE's IN FLIGHT section and the to-do drawer keep the grid's rows"). So on the desktop their header, items, "Finished to-dos" row and "Show less" row are one grid row each, tighter than every other list. Their headers also don't light as rows. The drawer only lights its fold button (`todo_drawer_hovered`), QUEUE only its toggle (`QueueSpot::Header`), and the history row never lights.

The desktop painter already handles bands anywhere on the grid: it paints them, maps the pointer back through them (`cell_in_bands`) and animates them during folds. So most of the work is in `aura-ui-terminal`. The desktop crate should only need test updates.

## Pitch for a docked list

The new file `renderer/list_drawer/pitch.rs` will hold a small `DockPitch`, built from the app's `ListPitch` (new accessor `App::list_pitch`). It measures drawer content in the front end's pixels, and in rows on a terminal:

- `line` is `tall(ITEM_ROWS)` for every item line. This includes wrapped title lines, each merge line and the blank row before the history.
- `single` is `tall(1)` for the header, the "Finished to-dos" row and "Show less".
- `cell` is the grid row height.
- `reach` is one cell. That is the half cell the desktop's band reaches into the border stroke on each side (`pitch.rs` `inset`), since a drawer always sits between two horizontal borders.
- `room(inner_rows)` returns the units available under the header: `rows*cell + reach - single`.
- `rows_for(units)` returns the grid rows for the header plus `units`: `ceil((single + units - reach) / cell)`, at least 1.
- `cap(rows)` turns a row cap (`MAX_TODO_ROWS`, `MAX_LOADED_ROWS`) into units: `rows*cell`.

With the default pitch (`cell` 1, `gap` 0) every value is 1 and `reach` is 0. So `room(R) = R-1`, `rows_for(u) = 1+u` and `cap(r) = r`, and the terminal lays out exactly as today. The existing terminal tests prove this.

**Decision:** caps stay as grid footprint, not as a count of lines. At the desktop pitch the default drawer is about as tall as today and shows a few fewer lines, with `+N more` counting the rest. This is how every other list behaves at the taller pitch.

## Recording the band

`app/list_bands.rs` is at 460 lines, so the new code goes in a submodule, `app/list_bands/dock.rs`:

- `App::list_pitch()` returns the pitch the front end set.
- `App::dock_band(buffer, (panel, rows), (shown, heads))` works only at a tall pitch. It pushes a band over the panel's columns (borders included) and the drawer's inner rows. It sets `shown`, `tall = tall(2)`, `single = tall(1)`, `heads` (filtered to `< shown`) and `lead = Some(single)` when the first head is 0.
- It also captures the band's cells from `buffer` right away. The panels' bands are captured in `renderer::render` before `render_below_chat` draws the drawers, so a band without its own capture would be read as fully covered. `cover_list_bands` still runs at the end of the frame, so menus and notices drawn over the drawer stay unstretched as elsewhere.

## To-do drawer changes

These changes are in `renderer/todo_drawer/mod.rs` and `rows.rs`. `rows.rs` is at 460 lines, so the fitting functions (`Fitted`, `fit_drawer`, `fit_loaded`, `rows_of`, `fit`, `scrolled`, `window`, `history_start`) move to `rows/fit.rs`. They now take a `Measure { columns, pitch }` instead of `columns`.

- `Entry::rows(columns)` keeps returning lines. A new `Entry::units(measure)` returns the pitch-weighted cost: `line` per item line, and for the history row `single` plus `line` when it has its blank gap row.
- `height()` returns `pitch.rows_for(fitted.rows) + BORDER_ROWS`. The folded header stays `BORDER_ROWS + 1`.
- `render()` computes `room = pitch.room(inner.height)` and caps it with `pitch.cap(MAX_TODO_ROWS)` or `cap(MAX_LOADED_ROWS)` inside the fit.
- `draw_rows` bounds drawing to the lines the units allow (`header.y + 1 + room / line`), so an entry cut short is cut at its pitch. It returns the number of lines drawn and the history title's row.
- After drawing (folded too), `render` calls `app.dock_band(frame.buffer_mut(), (area, inner), (1 + lines, heads))`, with heads being 0 and the history row's offset.
- Hit rects (header, items, history, `+N more`, maximize) stay in grid rows. The desktop maps the pointer back through the band.

## QUEUE panel changes

These changes are in `renderer/queue_panel/mod.rs`. It is at 480 lines, so first move the action buttons (`send_now`, `icon_action`, the width consts, `action_rects`, `action_spans`) into `renderer/queue_panel/actions.rs`.

- `height()` returns `pitch.rows_for(shown * ITEM_ROWS * line + less * single) + BORDER_ROWS`.
- `render()` computes the entries that fit: `(pitch.room(inner.height) - less*single) / (ITEM_ROWS*line)`.
- Entries draw from `header.y + 1`, two rows each, ending at `header.bottom() + shown*2` so "Show less" sits right under them.
- After drawing, call `dock_band` with `shown = 1 + 2*entries + less` and heads 0 plus the "Show less" offset.

## Hover on the fold headers

The shared header gets a hover flag, which every fold header uses:

- `list_drawer::Header` gains `hovered: bool`, passed to `ListHeading::with_hover`. That fills the row with `surface_hover`, as every list heading does.
- **To-do header:** `TodoDrawer` gains `header_hovered`, true whenever the pointer is anywhere on the header row (buttons and `+N more` included). It is set in `hover_todo_drawer` and on a header click. It is cleared in `drop_todo_drawer_hover` and in `set_todo_drawer_header(None)`. The existing `hovered` (which button lights) is unchanged.
- **"Finished to-dos":** `TodoDrawer` gains `history_hovered`, set from `history_row` in `hover_todo_drawer` and cleared with the row. `history_line` uses `CellState::of(false, hovered)` instead of `CellState::Normal`.
- Both new flags join `todo_drawer_pointer_state`, so a move onto or off them redraws.
- **QUEUE header:** lit when `queue_hover()` is `Header` or `More`. "Show less" also fills its row with `surface_hover` under the pointer and keeps its `foreground` text.

Folding, `+N more`/`less`, maximize/restore, counts, paging and clicks keep their current behavior. Only the drawing and hover state change.

## Tests

- Terminal, new `renderer/todo_drawer/tests/pitch.rs`: at `ListPitch { cell: 18, gap: 9 }` the drawer records one band over its inner rows with `tall` 23, `single` 27 and `lead` Some(27), and its heads hold 0 and the "Finished to-dos" row. The drawer is `rows_for` tall. A click on an item, the history row and the header still lands. With the default pitch no band is recorded and the heights match today.
- Terminal, new `renderer/queue_panel/tests/pitch.rs`: the same checks for QUEUE, with "Show less" as a head while expanded.
- Hover, in the same new files: after a `Moved` over the header, the header row's cells (first and last inner column) have `surface_hover` as background. The same holds for the "Finished to-dos" row and the QUEUE header. Moving away clears it.
- `rows/tests.rs`: update the `fit` calls to `Measure::rows(60)`.
- `aura-desktop`: run its tests. Fix pointer tests (`todo_rows_open_agent`, `todo_show_less`, `queue_show_less`, `chat_folds`, `fold_motion`) where they relied on one-row drawer rows, keeping what each asserts. If `fold_motion`'s `assert_smooth` fails because of the band, find out why in `paint/fold.rs` before changing the expectation.

## Docs and shipping

- Update `STYLEGUIDE.md`. Around line 1700, replace "QUEUE's IN FLIGHT section and the to-do drawer keep the grid's rows" with: the to-do drawer and QUEUE under the chat are docked lists at the list pitch (header and fold rows single-line, item lines at the two-line pitch); QUEUE's IN FLIGHT keeps the grid's rows. In the to-do drawer and QUEUE sections, note that the header, "Finished to-dos" and "Show less" fill with `surface_hover` under the pointer. Update the module docs of `todo_drawer` and `queue_panel` to match.
- The changelog fragment goes in `repos/aura-harness/changelog.d/to-do-drawer-and-queue-rows-standard-lin-rus367.md`, under "Changed".
- Work on the current branch `aura/to-do-drawer-and-queue-rows-standard-lin-rus367`, which is already named for this task. If it is not clean or not on the latest main, use `git_start_task` instead.
- Before `git_ship`, run these from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh`.

## Risks

- **Folded drawer header:** it is one grid row between two strokes, so on the desktop it paints at the full two-cell span between them, not exactly 27 px. Whole grid rows can't do better without leaving a gap. Open drawers come out within one cell of exact, shared across their lines.
- **Other drawers' rows:** RUS365 is changing the chat column's gaps and may touch `renderer/mod.rs` row allocation. This change does not edit `chat_column_rows`; it only changes what `todo_drawer::height` and `queue_panel::height` return.
- **Fold animation:** if the desktop's fold animation treats a band appearing or disappearing mid-fold badly, the fix belongs in `aura-desktop/src/paint/fold.rs` and gets its own test.
