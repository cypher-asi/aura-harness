---
name: Consistent icon buttons
overview: Make every icon button in the desktop app the same square as the title bar's buttons (about 23 px at the default font, 16 px icon centred, hover fill, no border). The work goes through the shared Button component, a design token and one desktop painter, and also covers the borderless bar boxes and an icon-only Stop button.
created_at: 2026-12-04T06:40:55Z
author: 201705c13240933726e3e0d79ed4febf93c75d863fd2805a457c8bdb7b0dc4a6
model: claude/claude-opus-5-5
machine: aura-rus330-2017
todos:
- id: branch
  content: git_start_task 'consistent icon buttons'
  status: pending
- id: token
  content: Add icon_button_side token in aura-ui design.rs with tests; wire tab_bar box_height and chrome Row height to it
  status: pending
- id: mark
  content: Button::style/mark adds icon-button mark; icon_button_mark decode and clear_icon_button_marks in button.rs with tests
  status: pending
- id: terminal
  content: Clear marks in renderer drop_covered unless front end draws icons; patch item.rs selected-row styles; fix style-equality tests
  status: pending
- id: stop
  content: Make Stop an icon-only Small button and update input tests
  status: pending
- id: brush
  content: 'Desktop paint/brush/buttons.rs: hide button cells, draw centred square fill and boxed icon; unit tests'
  status: pending
- id: chrome
  content: Borderless close/expand/scope boxes and icon tabs via shared icon_box helper; chrome/tests/icon_buttons.rs
  status: pending
- id: verify
  content: Re-run desktop snapshots and inspect dock, drawer header, input and bars
  status: pending
- id: docs
  content: Update docs/design-system.md and add changelog.d entry
  status: pending
- id: checks
  content: cargo fmt, clippy -D warnings, tests for touched crates, file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2 incl. merge queue notes
  status: pending
---

# Consistent icon buttons

Make every icon button in the desktop app the same square as the title bar's buttons (about 23 px at the default font, 16 px icon centred, hover fill, no border). The work goes through the shared Button component, a design token and one desktop painter, and also covers the borderless bar boxes and an icon-only Stop button.

## Todos

- [ ] git_start_task 'consistent icon buttons'
- [ ] Add icon_button_side token in aura-ui design.rs with tests; wire tab_bar box_height and chrome Row height to it
- [ ] Button::style/mark adds icon-button mark; icon_button_mark decode and clear_icon_button_marks in button.rs with tests
- [ ] Clear marks in renderer drop_covered unless front end draws icons; patch item.rs selected-row styles; fix style-equality tests
- [ ] Make Stop an icon-only Small button and update input tests
- [ ] Desktop paint/brush/buttons.rs: hide button cells, draw centred square fill and boxed icon; unit tests
- [ ] Borderless close/expand/scope boxes and icon tabs via shared icon_box helper; chrome/tests/icon_buttons.rs
- [ ] Re-run desktop snapshots and inspect dock, drawer header, input and bars
- [ ] Update docs/design-system.md and add changelog.d entry
- [ ] cargo fmt, clippy -D warnings, tests for touched crates, file-size check
- [ ] git_ship and report to COO2 incl. merge queue notes

<!-- end of generated header: edit below -->

## How it works today

The desktop draws icon buttons in two places, and they disagree.

- **The panel bars** (`surface/aura-desktop/src/chrome/`) draw the close, expand and `*` boxes, plus the icon tabs (the agents bar's Archive, Integrations and Bench, and the side panel's HOST computer), as squares `row.height` wide. All of them have a faint outline (`quads.rs` `close_quads`/`expand_quads`/`tab_box`, `tabs/draw.rs`). The window's title bar (`tab_bar/quads.rs`) shows what the user wants: a square `box_height` wide (`round(cell.h * 1.25)`, 23 px at 14 px), a 16 px Carbon icon in the middle, no outline, and a hover fill.
- **Grid buttons** are the terminal UI's `Button` (`ui/aura-ui-widgets/src/components/button.rs`), written as text. The desktop paints that text cell by cell. A Small icon button is ` X `, three cells, or four for icons whose plain glyph is two cells wide (Archive), so its width depends on the icon. The hosted icon is drawn across the glyph's cell and the next one, so it sits half a cell right of centre, with a blank on the left and nothing on the right. The dock's `Button::square` is two cells (16.8 x 18.2 px) holding a 16 px icon, with no padding. The hover fill is just the cells' background, so it is never square.

Snapshots (`AURA_DESKTOP_SNAPSHOTS`) confirm this: the agents, side and chat bars all outline their icon boxes.

## The design: one icon-button square

**Token.** Add `icon_button_side(cell_h)` to `ui/aura-ui/src/design.rs`, returning `round(cell_h * 1.25)` (23 px at the default font). The icon inside is `IconSize::Large.pixels` for that box (16 px). The title bar's `box_height` and the bars' `Row::height` use the token, so title bar, bars and grid share one size. The desktop wraps it as `shapes::icon::button_side(font_size)`. It works from the font's cell height, not the row's, so taller list-band rows keep the same square.

**Mark from the shared component.** `Button::style` gives an icon-only button (`ButtonContent::Icon`, any size) an underline-color mark, the same trick as `CONTENT_MARK`/`SHIMMER_MARK`. The mark is `Color::Rgb(0, 2, width << 4 | offset)`, where `offset` is the glyph's column inside the button. A button too wide to encode gets no mark and draws as it does today. `button.rs` exports `icon_button_mark(&Cell) -> Option<(width, offset)>` and `clear_icon_button_marks(&mut Buffer)`. `style()` sets only the underline color, so fg and bg stay the same. That means every call site that uses `style()` or `span()` is covered (dock, queue rows, drawer headers, input, app header, agent rows, copy buttons). The two call sites that build their own style on selected rows (`view/item.rs` `button_span` and `item_button_style`) patch in `Button::mark()`.

**Terminals keep plain cells.** In `renderer/mod.rs` `drop_covered`, after `collect_content_runs`, call `clear_icon_button_marks` unless `front_end_draws_icons()` is true. An icon-font terminal (`host_icons` through `appearance().icon_font`) is still a terminal, so its marks are cleared too. `PaneView::draw` keeps its marks, because only the desktop reads those buffers.

**Desktop painter.** A new `paint/brush/buttons.rs` is called from `Brush::piece`:
- It finds each marked cell that holds an Carbon icon character (`Icon::from_char`) and decodes the button's columns as `start = glyph - offset` and `start + width`.
- It copies the piece's looks only when a button is present. In the copy, the button's cells get the background of the nearest unmarked neighbour and are marked hidden, so `backgrounds` paints no per-cell fill and `cells` draws no glyph.
- It draws a square `button_side` wide, centred on the button's cells and on the row's middle. The square takes the button's own background, but only when that differs from the neighbour's (that is, when it is lit). The icon goes in the middle of the square at the boxed size, in the cell's fg. So the dock's front app stays in the accent and Stop stays red.
- The row cache keys on the cells, marks included, so caching, list bands, slides and folds all go through the same `piece`. The square is taller than a row by about 2.5 px each side. Rows below with a fill cover that sliver, which is acceptable.

**Borderless bars.** In `chrome/quads.rs`, the close, expand and `*` boxes lose their outline. They share one helper, `icon_box(out, rect, (on, over), palette) -> ink`: a hover fill and fg ink under the pointer, muted at rest, and accent ink while on. That helper replaces `box_colors` and the `*` box's `tab_box`. In `chrome/tabs/draw.rs`, the icon tabs use the same helper, with the shown tab in accent ink. They get no faint outline and no accent strokes. Labelled tabs and the title box keep theirs; another member owns tab styles.

**Stop.** `renderer/input/mod.rs` `stop_button` becomes `ButtonContent::Icon(Icon::Stop)` Small, three columns instead of eight. In the desktop it is a red-icon square like the rest.

## Decisions

- The standard size is the title bar's: a 23 px square and a 16 px icon at the default font, scaling with the font. Grid footprints in columns don't change, so terminal layouts and hit areas stay the same. Only the desktop draws the square, centred on the button's cells.
- I read "the expand button" exception as the panel bars' expand (maximize/restore) box. It keeps its box size, which is already the bar square, and loses its border as asked. The to-do drawer's ⤢ is a grid button and gets the standard square.
- A shown icon tab, and the `*` box while on, show their icon in the accent with no outline, the same way the dock shows the front app.
- The bars' close box goes borderless too, so every bar icon box matches.
- The window title bar keeps its own painting code. It already has the target look, and only its size comes from the shared token now.

## Tests and docs

- `button.rs`: every icon, at Small, Large and Square, carries a mark that decodes to its `width()` and glyph offset. Label and mark buttons carry none. fg and bg are unchanged. `clear_icon_button_marks` clears the marks. Fix the two style-equality tests (`button.rs`, `renderer/shell/dock.rs`) to compare fg and bg.
- `aura-ui` design: `icon_button_side(18.0) == 23.0`, and the Large icon in it is 16.
- Terminal renderer tests: no cell keeps a mark after a frame without host icons. Dock cells keep it with `set_host_icons(true)`. Update `renderer/tests/input_box.rs` for the icon-only Stop.
- Desktop: unit tests in `paint/brush/buttons.rs` for a lit Small button, a lit Square button and a resting one. Each draws one square fill (or none at rest), the icon's ink is centred within a pixel, and there is no per-cell background. A new `chrome/tests/icon_buttons.rs` checks that the close, expand, `*` and icon-tab boxes draw no outline, light with a square hover fill, and are the same size as the title bar's boxes. Update `chrome/tests/mod.rs`'s `*` box test.
- Re-run the desktop snapshots and inspect crops of the dock, the to-do drawer header, the input and the three bars.
- Update `docs/design-system.md` with the token row and a revised `ButtonSize::Square` row, plus Decisions for the desktop square, borderless bar boxes and Stop at three columns. Add a changelog entry at `repos/aura-harness/changelog.d/consistent-icon-buttons-rus330.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, tests for `aura-ui`, `aura-ui-widgets`, `aura-ui-terminal` and `aura-desktop`, and `scripts/check_file_size.sh`. Then `git_ship`.
