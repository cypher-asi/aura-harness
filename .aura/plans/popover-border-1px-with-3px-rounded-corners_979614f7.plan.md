---
name: Popover border 1px with 3px rounded corners
overview: Make the desktop's hover-card popover (the channel agents card and the member card) paint a 1 px border instead of 3 px, with its outer corners rounded to a 3 px radius, its fill following the curve. The terminal keeps its rounded box characters unchanged.
created_at: 2026-12-05T06:57:20Z
author: ea1182a49988348f328b4e369ebfcc2357b6334e7e20c6c544c882836cc58f78
model: claude/claude-opus-5-5
machine: aura-rus461-ea11
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: constants
  content: BORDER_WIDTH 1.0 and new CORNER_RADIUS 3.0 in aura-ui popup.rs
  status: pending
- id: shapes
  content: Rounded corner border and corner fill stamps in shapes/cells.rs and mod.rs
  status: pending
- id: brush
  content: Brush skips corner backgrounds and stamps the rounded fill in glyphs.rs
  status: pending
- id: tests
  content: Update shapes tests, add corner and brush tests
  status: pending
- id: docs
  content: Update popup docs, STYLEGUIDE and add a changelog.d entry
  status: pending
- id: ship
  content: fmt, clippy, tests, file size check, then git_ship
  status: pending
---

# Popover border 1px with 3px rounded corners

Make the desktop's hover-card popover (the channel agents card and the member card) paint a 1 px border instead of 3 px, with its outer corners rounded to a 3 px radius, its fill following the curve. The terminal keeps its rounded box characters unchanged.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] BORDER_WIDTH 1.0 and new CORNER_RADIUS 3.0 in aura-ui popup.rs
- [ ] Rounded corner border and corner fill stamps in shapes/cells.rs and mod.rs
- [ ] Brush skips corner backgrounds and stamps the rounded fill in glyphs.rs
- [ ] Update shapes tests, add corner and brush tests
- [ ] Update popup docs, STYLEGUIDE and add a changelog.d entry
- [ ] fmt, clippy, tests, file size check, then git_ship

<!-- end of generated header: edit below -->

## How the popover is drawn today

Both hover cards (the channel's agents-at-work card in the screenshot and a channel member's card) go through one component, `render_popup` in `crates/ui/aura-ui-widgets/src/components/popup.rs`. A terminal gets the rounded box characters. The desktop gets private-use edge characters (`aura_ui::popup::PopupEdge`), and `crates/surface/aura-desktop/src/shapes/cells.rs::popup_edge` paints each as a solid bar `BORDER_WIDTH` light lines thick (3.0 today) flush with the cell's outer sides, square at the corners. The card's fill is the cells' `card_fill` background, which the grid brush paints as one rectangle per row run (`paint/brush/mod.rs::backgrounds`), so the corners are square too.

## Decisions

- **1 px border.** `BORDER_WIDTH` in `crates/ui/aura-ui/src/popup.rs` becomes `1.0`. Like today it is in pixels at the default font size and scales with the panels' light lines, so a HiDPI display gets 2 px, matching the other borders.
- **3 px radius.** A new `CORNER_RADIUS: f32 = 3.0` sits next to it, scaled the same way. Only the card's four outer corners are rounded; the sides stay straight.
- **The fill follows the curve.** The pixels outside the rounded corner show what is under the card (the panel's background), not the card's fill. This needs the brush: it skips the background of a popup corner cell, and the corner symbol paints its own rounded fill in the cell's background colour, then the border over it.
- **Terminal unchanged.** It already draws `╭╮╰╯`.

## Desktop changes

- `shapes/cells.rs`: straight edges keep `popup_edge`, now 1 light line thick. Corners move to a new `popup_corner` that stamps, through the atlas like the other curved shapes (`pen::stamp`), a stroke along the two outer sides joined by a quarter arc of `CORNER_RADIUS * light(cell)`, inset half the stroke so it stays flush with the outer sides. A second function, `popup_corner_fill`, stamps the cell less the part outside the arc. Each gets its own `ShapeKey` shape id, so fill and border are cached apart.
- `shapes/mod.rs`: `draw` routes corner edges to `popup_corner`. A small `pub fn popup_corner_fill` and `is_popup_corner(c)` are exported for the brush.
- `paint/brush/mod.rs::backgrounds`: a cell whose symbol is a popup corner ends a run and is not filled. `paint/brush/glyphs.rs::symbol`: for a popup corner whose look's background is not the palette's, stamp `popup_corner_fill` in that background before `shapes::draw` paints the border.

The straight side cells and the rows between the corners are painted exactly as before, so nothing else about the card moves.

## Tests

- `shapes/tests.rs`: replace `a_popup_edge_is_a_bar_three_light_lines_thick_flush_with_its_outer_sides` with a check that a side edge is one light line thick (inked on the outer row, blank on the next). Add a corner check: its outermost pixel is not inked, the border is inked along both sides past the radius, and the fill stamp leaves the outer corner pixel blank and covers the cell's inner corner.
- A brush-level test (in `paint` tests) that paints a three-cell row of a popup's top (corner, top, corner) on `card_fill`, and checks the corner cells' outermost pixel is not painted in the fill while the middle cell is.
- The existing snapshot tests `shell/snapshot/member_card.rs` and `channel_active.rs` keep passing (`same_both_ways` compares the CPU and GPU paths, which share the quads).

## Docs and changelog

- Update the docs of `popup.rs` in `aura-ui` and `aura-ui-widgets`, and `STYLEGUIDE.md` (the "one border 3 px thick ... square at the corners" sentence), to 1 px with 3 px rounded corners.
- Add `repos/aura-harness/changelog.d/<branch>.md` under `Changed`.

## Checks

From `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-widgets -p aura-desktop`, `bash scripts/check_file_size.sh`, then `git_ship`.
