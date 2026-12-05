---
name: Main chat runs to its border strokes
overview: The desktop's native chat is clipped to the cells inside the chat body's border rows, while those rows draw their stroke through the middle of the cell, so half a row of empty space shows above the first line and below the last (a whole row in borderless themes). Let the chat reach into the border rows, up to the stroke or across a blank row, and pin that with tests.
created_at: 2026-12-04T17:48:13Z
author: b39c8ae92feaeb594c1bb2cf8a5058b6876ec251788b977187492091abdb57c8
model: claude/claude-opus-5-5
machine: aura-rus365-b39c
todos:
- id: shape
  content: Add shapes::horizontal_line with a test in shapes/tests.rs
  status: pending
- id: rims
  content: Add chat/rims.rs (GridCells, Rims::of) with table tests
  status: pending
- id: wire
  content: ChatCanvas.grid, paint_view/cut use Rims; chat_of and test callers pass the grid
  status: pending
- id: edges-test
  content: Add shell/pointer/tests/native_edges.rs pinning top/bottom to strokes, drawer, label and borderless theme
  status: pending
- id: docs
  content: Update scroll/paint module docs, desktop-native-chat.md and add the changelog fragment
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, cargo test -p aura-desktop, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and confirm it lands through the merge queue
  status: pending
---

# Main chat runs to its border strokes

The desktop's native chat is clipped to the cells inside the chat body's border rows, while those rows draw their stroke through the middle of the cell, so half a row of empty space shows above the first line and below the last (a whole row in borderless themes). Let the chat reach into the border rows, up to the stroke or across a blank row, and pin that with tests.

## Todos

- [ ] Add shapes::horizontal_line with a test in shapes/tests.rs
- [ ] Add chat/rims.rs (GridCells, Rims::of) with table tests
- [ ] ChatCanvas.grid, paint_view/cut use Rims; chat_of and test callers pass the grid
- [ ] Add shell/pointer/tests/native_edges.rs pinning top/bottom to strokes, drawer, label and borderless theme
- [ ] Update scroll/paint module docs, desktop-native-chat.md and add the changelog fragment
- [ ] Run fmt, clippy -D warnings, cargo test -p aura-desktop, check_file_size.sh
- [ ] git_ship and confirm it lands through the merge queue

<!-- end of generated header: edit below -->

## Where the gap comes from

The screenshot path in the assignment is not in this checkout, so the cause below comes from reading the code.

The chat panel's body is the inner area of a bordered block (`render_body_block` in `crates/ui/aura-ui-terminal/src/renderer/chrome.rs`). One grid row above it is the top border (`├────┤` under the hosted bar). One grid row below it is the bottom border, which is also the rule on top of the TO-DO drawer or input, and holds `↓ N lines below` while scrolled up. The desktop draws a box-drawing stroke through the **middle** of its cell (`shapes::center`), so each border row puts its line half a cell beyond the body.

The native chat (`crates/surface/aura-desktop/src/chat/paint.rs`, `paint_view`) takes its top and bottom from `pixels_of(view.body)` and clips to `HostedChat`'s body cells. The blocks are flush to those cell edges (RUS335 pinned that), but the cell edges are half a row short of each stroke. That leaves an empty band about 10 px tall above the first message and between the last line and the `↓ 16 lines` divider. Borderless themes leave the border rows blank, so there the band is a whole row. Side lists already solve this with rise and drop in `paint/bands/pitch.rs`. The chat never got the same treatment, and RUS218 did not touch it.

The outer panel gaps that RUS218 set do not change. No grid layout changes either: the App keeps scrolling by its rows. Only the desktop's pixel bounds and clip for the chat grow.

## The fix: let the chat reach into the border rows

- In `crates/surface/aura-desktop/src/shapes/mod.rs`, add `horizontal_line(c, cell) -> Option<(f32, f32)>`, the twin of `upright_line`. It returns the top and bottom pixel of the horizontal stroke `draw` paints through `cell` for a box-drawing char, using `box_edges` and `center`, or `None` when there is no horizontal stroke.
- Add a new module `crates/surface/aura-desktop/src/chat/rims.rs`, with its tests in `chat/rims/tests.rs`. It defines `GridCells<'a> { cells: &'a [Cell], cols: u16 }`, which derives `Default` and is re-exported from `chat/mod.rs`. It also defines `Rims::of(body, clip, grid, (origin, &metrics))`, which returns the chat's pixel top and bottom and extra open strips:
  - The row above `body` and the row below it are each classed by the cell at `body.x`. A horizontal stroke reaches to that stroke: the top stops at the stroke's bottom edge and the bottom at its top edge. A blank cell (whitespace symbol) reaches across the whole row. Anything else, or a cell off the grid, does not reach, and the edge stays the body's cell edge.
  - The strips cover only the columns of a clip rect that touches that body edge. They leave out the span from the first to the last cell of that row that is not of the row's kind. That keeps the chat out from under the `↓ N lines below` label and anything a menu drew there.
  - With an empty grid, as in unit tests, nothing reaches, so behaviour is exactly as today.
- In `chat/paint.rs`, `ChatCanvas` gets a `grid: GridCells<'a>` field. `paint_view` takes `top` and `bottom` from `Rims` instead of `pixels_of(view.body)`, so `Scroll`, following, the working line, `body()` and selection drag all use the reached edges. `cut` adds the strips to `open`, so drawing, `hit` and `covers` include them. The file is at 483 lines. If it passes 500, move `draw_placed` into `chat/paint/placed.rs`.
- In `crates/surface/aura-desktop/src/shell/refresh.rs`, `chat_of(front, with, grid)` takes the grid. `paint_frame` passes `GridCells { cells: &self.cells, cols: self.cols }`, the same grid the bands read. Update the other caller in `shell/tests/mod.rs`, and the two `ChatCanvas` literals in `chat/tests.rs`, which use `GridCells::default()`.

## Tests that pin the edges

- In `shapes/tests.rs`, check that `horizontal_line` edges sit where `─`, `├` and `┤` are inked, mirroring `an_upright_lines_edges_are_where_its_stroke_is_inked`, and that it is `None` for `│` and letters.
- In `chat/rims/tests.rs`, table-driven over a small ratatui `Buffer`, cover four cases:
  - Stroke rows on both sides reach to the stroke edges.
  - Blank rows reach the full row.
  - A bottom stroke row carrying ` ↓ 3 lines below ` opens strips everywhere but the label's span.
  - A text row, or no grid, does not reach.
- Add a new `crates/surface/aura-desktop/src/shell/pointer/tests/native_edges.rs`, with its `mod` line in `pointer/tests/mod.rs`, on the real painter:
  - In the default theme, `painter.chat().body()` top is within a stroke width of the middle of the row above `view.body`, and its bottom within a stroke width of the middle of the row below. Use `support::cell_point` for the row middles.
  - With to-dos set so the drawer sits under the chat, the bottom meets the drawer's top rule.
  - Scrolled to the top, the first block's top is on that edge. Following, the last block ends on it.
  - Scrolled up, `covers` is true just under the body's bottom cell edge in a stroke column and false in a cell of the label.
  - With `set_panel_borders(false)` and `follow_appearance`, the top is the top of the blank border row, flush under the bar, and the bottom is the bottom of the blank row.
- The existing `native_follow.rs` tests keep passing, since they measure against `body()`.

## Docs and changelog

- In `chat/scroll/mod.rs` and the `chat/paint.rs` module docs, say that the body runs on into the border rows, to the stroke or across a blank row.
- In `docs/desktop-native-chat.md`, extend the "Column and flush ends" row with the same.
- Add the changelog fragment `repos/aura-harness/changelog.d/main-chat-still-has-a-top-and-bottom-gap-rus365.md`, a `##### Fixed` entry.

## Checks

From `repos/aura-harness`, run `cargo fmt`, then `cargo clippy -p aura-desktop --all-targets -- -D warnings`, then `cargo test -p aura-desktop`, then `bash scripts/check_file_size.sh`. Ship with `git_ship` on the current branch `aura/main-chat-still-has-a-top-and-bottom-gap-rus365`.

## Decisions

- The reach follows the bands' rule: half a row to a stroke. It stops exactly at the stroke's edge rather than the cell's middle, so text never paints over the line.
- In a borderless theme a blank border row is taken whole. This follows "any theme", and the nearest visible edge there is the bar above or the input or drawer below.
- The label cells stay out of the reach, so a scrolled-up chat never draws over `↓ N lines below`.
