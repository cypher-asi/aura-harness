---
name: 'Plan bar: full-bleed hover and drawer alignment'
overview: Make the plan bar above the to-do drawer a list band drawn at the drawer's pitch with the drawer's icon marking, so in the desktop its hover runs border to border and its dot, title, subtitle and count sit in the drawer's columns, with terminal and pixel tests to hold it.
created_at: 2026-12-05T06:25:19Z
author: 5a59fc6c694bd366435f03a20ae6168bff40eaeb03035aca2e0a185d6e0638a6
model: claude/claude-opus-5-5
machine: aura-rus460-5a59
todos:
- id: pitch
  content: Add DockPitch::rows_for_lines with a unit test in list_drawer/pitch.rs
  status: pending
- id: bar
  content: 'Plan bar: hosted dot, height from DockPitch, record a dock band after drawing; update docs'
  status: pending
- id: tui-tests
  content: 'Terminal tests plan_bar/tests/columns.rs: columns, ICON_MARK, hover fill, band at desktop pitch, none in terminal'
  status: pending
- id: desk-tests
  content: 'Desktop pixel tests plan_bar_columns.rs: dot centre, text x, full-bleed hover at two widths'
  status: pending
- id: checks
  content: fmt, clippy -D warnings, aura-ui-terminal and aura-desktop tests, check_file_size.sh
  status: pending
- id: ship
  content: Changelog fragment and git_ship
  status: pending
---

# Plan bar: full-bleed hover and drawer alignment

Make the plan bar above the to-do drawer a list band drawn at the drawer's pitch with the drawer's icon marking, so in the desktop its hover runs border to border and its dot, title, subtitle and count sit in the drawer's columns, with terminal and pixel tests to hold it.

## Todos

- [ ] Add DockPitch::rows_for_lines with a unit test in list_drawer/pitch.rs
- [ ] Plan bar: hosted dot, height from DockPitch, record a dock band after drawing; update docs
- [ ] Terminal tests plan_bar/tests/columns.rs: columns, ICON_MARK, hover fill, band at desktop pitch, none in terminal
- [ ] Desktop pixel tests plan_bar_columns.rs: dot centre, text x, full-bleed hover at two widths
- [ ] fmt, clippy -D warnings, aura-ui-terminal and aura-desktop tests, check_file_size.sh
- [ ] Changelog fragment and git_ship

<!-- end of generated header: edit below -->

## Why the bar looks off today

The plan bar is drawn by `crates/ui/aura-ui-terminal/src/renderer/plan_bar/mod.rs`. It is the only section in the column under the chat that does not go through the drawer machinery, and both visible problems come from that. The bar is drawn only in this one place; the desktop paints it from the terminal UI's grid, so fixing the renderer fixes both front ends.

- **Hover inset.** The to-do drawer and the queue panel record themselves as list bands (`App::dock_band` in `app/list_bands/dock.rs`). In the desktop, a band's row fills run on to the side border lines (`Borders::within` in `aura-desktop/src/paint/bleed.rs`) and from the stroke above to the stroke below (`RowPitch` rise and drop in `paint/bands/pitch.rs`). The plan bar records no band. Its hover fill stops half a cell short of each side line, and half a cell short of the strokes above and below.
- **Bullet offset.** Drawer items build their dot with `StatusIcon::new(..).hosted(app.host_icons())`. That marks it with `ICON_MARK`, so the desktop centres it across the two-cell icon column under the chevrons. The plan bar's `plan_lines` leaves the dot unmarked, so it is painted in its own cell. That is half a cell left, which matches the 116 px against 122 px in the report.
- **Title, subtitle and count.** These already come from the same row components as drawer items (`wrapped_list_row` and `detail_row`, at the same inner width). The title and subtitle therefore share the drawer's text column. The count's time cell ends `ROW_INSET` before the right border, the same place the drawer header's actions end. Tests will hold both.

## The change

Use the drawer's own metrics and band rather than offsets.

- In `plan_lines`, mark the dot as hosted: `StatusIcon::new(..).hosted(icons)`, where `icons` is `app.host_icons()`, exactly as `todo_drawer/rows/item.rs` does. A terminal leaves it unmarked, as before.
- Add `DockPitch::rows_for_lines(lines)` in `renderer/list_drawer/pitch.rs`. It gives the grid rows that a headerless strip of item lines needs between two border strokes: `ceil((lines * line - 2 * rise) / cell)`, at least 1. At the grid pitch it equals `lines`, so the terminal layout does not change. At the desktop pitch (cell 18, gap 9) it gives 1, 2, 3, 5 and 6 rows for 1 to 5 lines. A unit test sits next to the existing pitch tests.
- `plan_bar::height` measures with `DockPitch::of(app.list_pitch())` and `rows_for_lines(row_count(..))`, plus the border row. For a one-line name the height stays 3 rows everywhere.
- At the end of `plan_bar::render`, after the lines and the hover fill are drawn, count the lines drawn. Then call `app.dock_band(frame.buffer_mut(), (area, inner), (drawn, Vec::new()))`. The band spans the panel's columns (borders included) and every inner row down to the bottom border, with no headings. The desktop then scales the lines to fill the span from stroke to stroke and bleeds the fills on to both side lines. The pointer is mapped back through the band, so the stretched area still hovers and clicks the bar. In a terminal, `dock_band` records nothing.
- Update the module docs of `plan_bar/mod.rs` to say that the bar is a band at the drawer's pitch and that its dot is marked like the drawer's.

Nothing in the to-do drawer, the queue panel or the desktop painter changes. This keeps clear of RUS458's drawer collapse animation and RUS459's chevron work. The only shared edit is the new `DockPitch` method and making a few test helpers `pub(super)`.

## Tests

Terminal UI: add `renderer/plan_bar/tests/columns.rs` and put `mod columns;` in `plan_bar/tests.rs`. These tests pin the clock with `app.pin_clock(..)` and call `hold_loading_waits()`. They render a plan in the "building" stage with open and done to-dos at screen widths 90, 120, 160 and 220.

- The plan's dot sits in the same column as the drawer dots and the header chevron. It carries `ICON_MARK` exactly when `set_host_icons(true)`.
- The title and `plan · building` start in the same column as the drawer item's text and detail.
- The count `1/3` ends `ROW_INSET` before the right border. That is the same column where the drawer header's last action ends.
- Hovered, both bar rows fill from the first to the last inner cell.
- At `ListPitch { cell: 18, gap: 9 }` one band covers the bar. Its columns run from the panel's left border to its right border, its rows end on the bar's bottom border, `shown` is the lines drawn and `heads` is empty. With the default pitch, no band is recorded.

Desktop: add `shell/pointer/tests/plan_bar_columns.rs`, with `mod plan_bar_columns;` in `pointer/tests/mod.rs`. It reuses `Shot`, `icon_centre`, `icon_cell` and `borders_beside` from `drawer_columns.rs`, which become `pub(super)`. The `Stage` runs on its made-up clock with loading waits held, and no sleeps. The stage seeds an agent, a plan with a stage, and to-dos. Each test runs at two window widths through `shell.resized(..)`.

- The plan dot's painted centre is within 1 px of the drawer dots' centre and the TO-DO chevron's centre.
- The painted plan title and subtitle start at the same x as the drawer item's text and detail.
- With the pointer on the plan title, there is no background pixel between either side border line and the inset cell. A column of pixels under the title, from just below the stroke above to just above the stroke below, is all hover fill.

## Checks and shipping

Run everything from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`, which also catches any existing desktop test with a plan set, such as `chat_folds`, that moves with the new band
- `bash scripts/check_file_size.sh`

Then write `repos/aura-harness/changelog.d/<branch-suffix>.md` under the title "Plan bar lines up with the to-do drawer", with a `##### Fixed` entry. The entry says that the hover now fills the panel edge to edge, and that the dot, title, subtitle and count sit in the drawer's columns in the desktop app. Ship with `git_ship`.
