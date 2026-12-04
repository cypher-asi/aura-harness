---
name: Collapsible headers and list item rows
overview: Make side-panel list headers, items and pinned action rows ("+ New channel") share one leading column, one row height and one font size on the desktop. Today the fold arrow sits half a cell right of the dots and marks under it, headers in two-line lists are shorter than a row, and the pinned row sets its own height.
created_at: 2026-12-04T06:46:39Z
author: dd1656b2b8d0c57029905c9e0cc52c38944c425c56187a7277166f0bb02e7eef
model: claude/claude-opus-5-5
machine: aura-rus333-dd16
todos:
- id: icon-mark
  content: Add ICON_MARK and StatusIcon::hosted; mark hosted one-column icon glyphs in list rows, clear for terminals
  status: pending
- id: desktop-centre
  content: 'Desktop Look/Brush: paint ICON_MARK cells centred across the icon column'
  status: pending
- id: band-shape
  content: ListBand single/heads/pinned fields, ListRow heights, Body::draw_rows -> App::shape_list_band
  status: pending
- id: row-pitch
  content: Generalize RowPitch for head and pinned rows; clip, cell_in_bands, holds, row_top
  status: pending
- id: pinned-paint
  content: Move paint_pinned to bands/pinned.rs, paint at band pitch with or without border, covered cells unstretched
  status: pending
- id: tests
  content: Unit, paint and snapshot tests for alignment, heights and font size; fix tests assuming uniform pitch
  status: pending
- id: docs
  content: STYLEGUIDE, design-system Decisions, changelog.d entry
  status: pending
- id: verify-ship
  content: fmt, clippy -D warnings, tests, file-size check, git_ship
  status: pending
---

# Collapsible headers and list item rows

Make side-panel list headers, items and pinned action rows ("+ New channel") share one leading column, one row height and one font size on the desktop. Today the fold arrow sits half a cell right of the dots and marks under it, headers in two-line lists are shorter than a row, and the pinned row sets its own height.

## Todos

- [ ] Add ICON_MARK and StatusIcon::hosted; mark hosted one-column icon glyphs in list rows, clear for terminals
- [ ] Desktop Look/Brush: paint ICON_MARK cells centred across the icon column
- [ ] ListBand single/heads/pinned fields, ListRow heights, Body::draw_rows -> App::shape_list_band
- [ ] Generalize RowPitch for head and pinned rows; clip, cell_in_bands, holds, row_top
- [ ] Move paint_pinned to bands/pinned.rs, paint at band pitch with or without border, covered cells unstretched
- [ ] Unit, paint and snapshot tests for alignment, heights and font size; fix tests assuming uniform pitch
- [ ] STYLEGUIDE, design-system Decisions, changelog.d entry
- [ ] fmt, clippy -D warnings, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## What the desktop draws today (measured)

I rendered the desktop snapshot screens (`AURA_DESKTOP_SNAPSHOTS`, CHANNELS and a channel's MEMBERS) and measured the pixels. The terminal UI lays every row out the same way: a one-column inset, a two-column icon column (`ICON_COLUMNS`), a gap, then the name at `NAME_COLUMN`. The desktop paints that grid. Three things break the shared look:

- **The leading column is off.** A Carbon icon (the fold chevron, `+`, a folder) is drawn across both icon cells, so its centre is the middle of the column. A one-column glyph (an agent's `●`, the spinner, CHANNELS' `#`, AGENTS' `@`) is drawn in the first cell only. In MEMBERS the ACTIVE chevron's centre is at x=1024.5 and the member's spinner at 1020.0. In CHANNELS the pinned `+` is at 42.5 and the `#` above it at 37.5. That is half a cell, about 4 to 5 px.
- **Headers in multi-line lists are short.** A band paints every row at one pitch, so a heading takes one line of a two-line item. ACTIVE is painted 24 px tall, but a single-line row (CHANNELS) is 27 to 28 px. HISTORY and QUEUE day headings are cut the same way (1.25 and 1.125 rows).
- **The pinned action row sets its own height.** `paint_pinned` (`paint/bands.rs`) paints it at a fixed 1.5 cells, and only when a horizontal border lies under it. The band's rows above stretch to fill their span instead, so the two differ in short panels. With the panel's borders turned off, the pinned row is painted one grid row (18 px) tall.

Font size is already shared. Heading labels, item names and the pinned label are all content-face runs at the grid's font size: cap height is 11 px for ACTIVE, Idle, the channel names and New channel. Headings still read larger because the design system draws them in capitals. That is a recorded decision, so I keep it and pin the shared size with a test.

## Phase 1: One leading column

Every glyph in the icon column gets centred in that two-cell column, as the Carbon icons and the aura ring already are. This moves only the one-column marks. The icons keep their place, so the folder, `+` and chevron rows don't shift.

- In `aura-ui-widgets/src/components/list_row/cells.rs`, add `ICON_MARK: Color = Color::Rgb(0, 1, 4)` beside `CONTENT_MARK` and `SHIMMER_MARK`. It is an underline colour that marks a cell, not a drawn underline.
- In `list_row.rs`, give `StatusIcon` a private `centred` flag and a `StatusIcon::hosted(self, icons: bool) -> Self` method. It sets the flag only when the front end draws icons, the glyph is one column wide, and the glyph is not an icon's private-use character (`Icon::from_char`). `icon_lead` and `indented_row` add `underline_color(ICON_MARK)` to a flagged glyph's span.
- Apply it where rows know they are hosted: `ListItem::laid_out` and `ListItem::wrapped` in `aura-ui-terminal/src/view/item.rs` (from `self.icons`), and QUEUE's `icon_lead` call in `renderer/queue_panel/mod.rs` (from `app.host_icons()`). Headings need nothing: their hosted chevron is a Carbon icon.
- In `App::collect_content_runs` (`app/prose.rs`), clear `ICON_MARK` when `!front_end_draws_icons()`. A terminal that uses the Carbon icon font then never gets the mark.
- On the desktop, `Look::of` (`paint/brush/mod.rs`) reads the mark into a `centred` field. `Brush::cells` paints a centred cell through `symbol()` half a cell to the right, before the plain-ASCII branch, so `#` and `@` move as well. Held spinner quads carry their own area, so the retouched spinner moves with them.

## Phase 2: One row height for headers and action rows

The rule is that a heading and the pinned row are always painted at the list's single-line row height (a cell plus `LIST_ITEM_GAP_EM`). Items keep their own lines. All of them stretch or shrink by one shared factor so the band stays exactly full.

**The terminal UI says which rows these are.**
- `ListBand` (`app/list_bands.rs`) gets three fields. `single` holds the pixels of a one-line row; it defaults to `tall`, and `list_items` sets it to `pitch.tall(1)`. `heads` holds the offsets of heading lines within the band. `pinned` says the band's next row holds the list's pinned item. `capture` and `cover` also take in the pinned row, so a menu drawn over it is known.
- `ListRow::height` and `ListItem::height` (`view.rs`, `view/item.rs`) count a row's lines without drawing them. `ListView::heading_lines` turns those counts into heading offsets: a title after its gap row, and only offsets on screen.
- `Body::draw_rows` (`renderer/chrome.rs`) calls a new `App::shape_list_band(rows, heads, pinned)`. It finds the band starting at `rows.y` and sets `pinned` only when the pinned rect sits right under the band. This runs in a terminal too, where there is no band, so nothing changes there.

**The desktop paints by those heights.**
- `RowPitch` (`paint/bands/pitch.rs`) gains the band's head offsets and pinned flag. The nominal height of each drawn row is `tall`, or `single` for a head, plus `single` for the pinned row. The span grows by the pinned grid row, and by half a cell when a border lies under it. Then scale = span / nominal, applied when the two differ by half a pixel or more. `top(k)` adds item and head heights using `partition_point` over the heads, and `row_at` searches over `top`. A new `pinned_top()` gives where the pinned row starts, and `is_flat` also requires no pinned row.
- `paint_band_piece` clips the band's rows at `pinned_top()` when it has a pinned row.
- `paint_pinned` moves to a new `paint/bands/pinned.rs`, which keeps `bands.rs` under 500 lines. It paints the row at the band's `pinned_top()` and pinned height, with or without a border under it. Where a menu covers the pinned row, it paints the band's copy stretched and the menu's cells unstretched on top, as `paint_band_piece` does. The `hbar` guess is dropped in favour of the flag.
- `cell_in_bands` and `holds` map the pointer over the pinned row, and the half border under it, to the pinned grid row. `row_top` (`paint/bands/rows.rs`) returns `pinned_top()` for that row, so folds move it right.

## Phase 3: Tests, docs, ship

- In `aura-ui-widgets`, test that a hosted one-column glyph is marked and that a Carbon icon, a two-column aura or a terminal row never is.
- In `aura-ui-terminal`, test that `heading_lines` handles gaps, multi-line items and rows off screen. A `list_bands` test checks that CHANNELS and MEMBERS bands carry their heads and pinned flag. A `left_panel_design` test checks that the icon glyph cell carries `ICON_MARK` only when hosted.
- In the desktop paint unit tests, add `paint/bands/tests/heights.rs`. It checks that a head in a two-line band is painted as tall as a single-line row and items share the rest, that the pinned row has the band's row height with a border under it and without one, and that the pointer maps to the pinned row.
- In `paint/tests`, check that a centred `●` and `#` have the same inked centre as a Carbon chevron in the cell before them, within 1 px.
- Add desktop snapshot tests (`shell/snapshot/`): CHANNELS with a group, where the chevron, `#` and pinned `+` centres line up and the heading, items and pinned row are equally tall, and MEMBERS, where ACTIVE's chevron lines up with the member dot and ACTIVE is a single-line row tall. The same screens also check that heading, item and pinned labels have equal cap heights.
- Fix existing tests that assumed one pitch for every band row or a fixed 1.5-cell pinned row (`taller_rows.rs`, `lists/mod.rs`, `panels.rs`, `panel_projects.rs`, `bands/tests.rs`).
- Update `STYLEGUIDE.md` (List headings, and the lists paragraph on row room) and `docs/design-system.md` Decisions, and add `repos/aura-harness/changelog.d/collapsible-headers-and-list-item-rows-rus333.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop` and `bash scripts/check_file_size.sh`, then `git_ship`. The branch `aura/collapsible-headers-and-list-item-rows-rus333` is already this task's, made fresh from main.

## Decisions

- **Centre in the icon column, not on its first cell.** One-column marks move half a cell right, and Carbon icons stay where they are. This matches the design system's two-cell icon column and the working aura ring.
- **"One row height" means the single-line row.** Headings and pinned action rows are always a single-line row tall, including in MEMBERS, HISTORY, QUEUE and TASKS. Two-line and four-line items keep their lines.
- **Capitals stay.** Font size is already equal (measured). Sentence-case headings would reverse the design system's recorded decision, so that change is left to the user.
- **Out of scope:** info documents (INFO's facts, POLICIES, HOST) keep the grid's row height, as STYLEGUIDE decides. The chat column's drawers, icon button sizing, borders, the top bar and theme tabs belong to the other members' tasks.

## What could go wrong

- Any test that clicks a row by computing uniform band pitch will move. Those tests go through `band_row_span`, which uses the new pitch, so most follow on their own.
- A list with many headings gets compressed rows when heads overflow the span. Everything stays inside the band and equal, just a little shorter.
- Another member's border work may touch `paint_pinned`'s hbar logic or the panel themes. If the merge queue reports a conflict, I'll pull and resolve on this branch.
