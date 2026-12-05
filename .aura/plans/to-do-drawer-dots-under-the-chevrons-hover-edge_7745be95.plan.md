---
name: 'To-do drawer: dots under the chevrons, hover edge to edge'
overview: Put the drawer items' status dots on the same centre line as the fold chevrons by marking them as icon-column marks, and make a hovered drawer row's fill run on to the drawer's border lines on the desktop. Both fixes also apply to the maximized drawer and the queued-messages (QUEUE) drawer.
created_at: 2026-12-04T19:25:37Z
author: acfb26e8cef767cd8fd89c9ed14c57c35b41549403ea7ab18d60ecccde39ea2d
model: claude/claude-opus-5-5
machine: aura-rus392-acfb
todos:
- id: branch
  content: git_start_task and pull main
  status: pending
- id: tui-mark
  content: Mark drawer item, merge and queued-entry dots with StatusIcon::hosted(app.host_icons())
  status: pending
- id: desktop-bleed
  content: Cut bands at their border columns and add Borders::with_band in paint_row
  status: pending
- id: tests-unit
  content: Add bleed unit test for a docked band without a pane, and TUI icon-column tests
  status: pending
- id: tests-stage
  content: 'Add desktop stage pixel tests: dot/chevron centres (open, maximized, QUEUE) and hover reaching both edges'
  status: pending
- id: changelog
  content: Write changelog fragment
  status: pending
- id: verify
  content: Run fmt, clippy -D warnings, file-size script, aura-desktop and aura-ui-terminal tests
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# To-do drawer: dots under the chevrons, hover edge to edge

Put the drawer items' status dots on the same centre line as the fold chevrons by marking them as icon-column marks, and make a hovered drawer row's fill run on to the drawer's border lines on the desktop. Both fixes also apply to the maximized drawer and the queued-messages (QUEUE) drawer.

## Todos

- [ ] git_start_task and pull main
- [ ] Mark drawer item, merge and queued-entry dots with StatusIcon::hosted(app.host_icons())
- [ ] Cut bands at their border columns and add Borders::with_band in paint_row
- [ ] Add bleed unit test for a docked band without a pane, and TUI icon-column tests
- [ ] Add desktop stage pixel tests: dot/chevron centres (open, maximized, QUEUE) and hover reaching both edges
- [ ] Write changelog fragment
- [ ] Run fmt, clippy -D warnings, file-size script, aura-desktop and aura-ui-terminal tests
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Why the column is ragged and the hover is inset

The drawer is drawn by the terminal UI into grid cells, and the desktop paints those cells (`crates/surface/aura-desktop/src/paint`).

**Dots versus chevrons.** With host icons on, the header chevron and the "Finished to-dos" chevron are Carbon icons. The desktop draws an icon across its own cell and the blank cell after it, so its centre sits on the line between the two icon-column cells. A one-column dot (`◐`, `●`, `○`) is painted in the middle of its own cell, half a cell (about 4 px) to the left, unless its cell carries `ICON_MARK`. `StatusIcon::hosted(icons)` sets that mark, and the side panels' list rows already call it through `view/item.rs`. The drawers never call it:

- `renderer/todo_drawer/rows/item.rs`, `item_lines`: `StatusIcon::new(dot.glyph(), …)`.
- `renderer/todo_drawer/rows/merge.rs`, `merge_lines`: the merge entry's dot or spinner.
- `renderer/queue_panel/mod.rs`, `render_entry`: the queued message's dot. The row already has `look.icons`.

The maximized drawer goes through the same `draw_rows`, so it gets the same fix. In a terminal the chevron (`▾`) and the dot are both one column wide and sit in the same column, so they already line up. The mark only applies when host icons are on, so the terminal output does not change.

**Inset hover.** The grid fill of a hovered row already covers the drawer's whole inner width (`Paragraph::style` on the `inner` row rect). On the desktop, a panel's side border is a line drawn down the middle of its cell. The fill is extended across that half cell only for pieces next to a pane from `view.panes` (`paint/bleed.rs`, `Borders::of`). Those panes come from `pane_chrome`, and the chat pane is only `chat_column[0]`, the chat body. The drawers below it (to-do, bench, queue) are in no pane, so their rows are never cut at the borders and never extended: half a cell of background is left on each side. The drawers are recorded as `ListBand`s whose columns include the panel's borders (`app/list_bands/dock.rs`), and the desktop always uses the taller list pitch, so the band can serve as the boundary.

## Changes

Terminal UI (`crates/ui/aura-ui-terminal`):

- Add an `icons: bool` parameter to `item_lines`, and call `.hosted(icons)` on its `StatusIcon`. `entry_lines` passes `app.host_icons()`. The existing calls in `rows/tests.rs` pass `false`.
- Add the same parameter to `merge_lines`, so the merge dot or spinner is centred as a working member's spinner is.
- In `queue_panel/mod.rs`, change the dot to `StatusIcon::new(…).hosted(look.icons)`.
- Leave the text column, wrapping and header unchanged.

Desktop (`crates/surface/aura-desktop/src/paint`):

- `bands.rs`, `cut_bands`: for each band crossing the row that is wider than two columns, also cut at `columns.start + 1` and `columns.end - 1`. A band's edge cells then become their own pieces, as a pane's border cells already are. For side-panel bands these cuts already exist through their pane, so nothing changes there.
- `bleed.rs`: add `Borders::with_band(self, band: Option<&ListBand>, columns)`. It fills in a missing left border when `columns.start == band.columns.start + 1`, and a missing right border when `columns.end == band.columns.end - 1`. `Brush::bleed` already checks that the border cell holds an upright line with no fill of its own, so a band edge that is not a border stays as it is.
- `mod.rs`, `paint_row`: look up the band first, then compute `Borders::of(panes, …).with_band(band, &columns)`. The file is at 490 lines, so the change has to stay small.

The QUEUE side-panel tab (`renderer/channel_queue/rows.rs`, `title_row`) also builds its dot without `.hosted`. That is RUS387's list-row code, which is being changed now, so it stays out of this task and goes into the report as a follow-up.

## Tests

- `paint/bleed/tests.rs`: add `a_docked_bands_fill_runs_on_to_its_border_lines_without_a_pane`. It uses the existing `panel()`, `shade()` and band set-up with `paint(&buffer, &[], &[band])`, and checks that the red fill reaches the blue lines. This fails today.
- New `shell/pointer/tests/drawer_columns.rs`, registered in `pointer/tests/mod.rs`, renders full stages to pixels:
  - The to-do drawer has an item in progress, pending items and a finished one, so "Finished to-dos" shows. The inked centre in the two icon-column cells of the header chevron row, each dot row and the history chevron row must agree within 1 px. The same check runs again after clicking the maximize button.
  - The QUEUE drawer's dots must line up with its header chevron.
  - With the pointer on a to-do, at the row's middle, every pixel between each border stroke and the first inner cell must be the hover colour, with none of the palette background left.
- New TUI tests:
  - `renderer/todo_drawer/tests/icon_column.rs`, registered in `todo_drawer/tests.rs`: with `set_host_icons(true)`, the dot cells are in the chevron's column and carry `ICON_MARK`. Without host icons, `▾` and the dots share a column and carry no mark.
  - `renderer/queue_panel/tests/icon_column.rs`: the same check for queued entries.

## Finishing

- Call `git_start_task` for this task, and `git pull` main first, since RUS382's change has landed.
- Add a changelog fragment at `repos/aura-harness/changelog.d/<branch tail>.md`, with Fixed entries for the alignment and the hover.
- From `repos/aura-harness`, run `cargo fmt --all`, `cargo clippy -p aura-desktop -p aura-ui-terminal --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, `cargo test -p aura-desktop --lib` and `cargo test -p aura-ui-terminal --lib todo_drawer queue_panel`. Then call `git_ship`.

## Risks

- Extra cuts inside a band change how a few rows are split into pieces. The grid is monospaced and each piece is painted per cell, so pixels only change where a border now gets a fill run on to it. The existing band, fold and snapshot tests in `aura-desktop` are there to catch any drift.
- Pixel tests can be fragile, so they measure inked bounding boxes with a 1 px tolerance, as `paint/tests/icon_column.rs` does, rather than exact colours or hashes.
