---
name: Equal gaps above and below the panels
overview: In the desktop window the panels sit 11 px farther from the window's top edge than from its bottom edge, because the grid is centred under the app bar instead of in the whole window. Move the grid so both gaps are equal to the pixel at every window size, pin it with a test that measures rasterized pixels, and pin the terminal UI's existing symmetry with a test of its own.
created_at: 2026-12-02T05:18:32Z
author: 92e04e0293538c6437211e5c53c504b324f1a4330014e7763ff32c4af7dfe035
model: claude/claude-opus-5-5
machine: aura-rus218-92e0
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: export-const
  content: Export ROWS_UNDER_PANELS from aura-ui-terminal (renderer/mod.rs, lib.rs)
  status: pending
- id: grid-math
  content: Change Metrics::top and Metrics::grid in aura-desktop grid.rs to equalize window gaps; update docs
  status: pending
- id: grid-test
  content: Rewrite grid.rs unit test for the new rule over a range of heights
  status: pending
- id: pixel-test
  content: Add shell/snapshot/gaps.rs measuring rasterized gaps at common window sizes and scales
  status: pending
- id: terminal-test
  content: Add renderer/tests/edge_gaps.rs pinning the terminal UI's symmetric gaps
  status: pending
- id: checks
  content: Run fmt, clippy, tests for aura-desktop and aura-ui-terminal, file-size check
  status: pending
- id: ship
  content: Write changelog.d fragment and git_ship; report measurements to COO2
  status: pending
---

# Equal gaps above and below the panels

In the desktop window the panels sit 11 px farther from the window's top edge than from its bottom edge, because the grid is centred under the app bar instead of in the whole window. Move the grid so both gaps are equal to the pixel at every window size, pin it with a test that measures rasterized pixels, and pin the terminal UI's existing symmetry with a test of its own.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Export ROWS_UNDER_PANELS from aura-ui-terminal (renderer/mod.rs, lib.rs)
- [ ] Change Metrics::top and Metrics::grid in aura-desktop grid.rs to equalize window gaps; update docs
- [ ] Rewrite grid.rs unit test for the new rule over a range of heights
- [ ] Add shell/snapshot/gaps.rs measuring rasterized gaps at common window sizes and scales
- [ ] Add renderer/tests/edge_gaps.rs pinning the terminal UI's symmetric gaps
- [ ] Run fmt, clippy, tests for aura-desktop and aura-ui-terminal, file-size check
- [ ] Write changelog.d fragment and git_ship; report measurements to COO2

<!-- end of generated header: edit below -->

## How it works today

The desktop window (`crates/surface/aura-desktop`) draws the app bar (`tab_bar.rs`) across the top. Its height `B` is `pad + round(1.25 * cell height)`, which is 29 px at the default 14 px font. The terminal UI's cell grid fills the area under it, and `Metrics::grid` and `Metrics::top` in `src/grid.rs` lay out that grid. `top` splits the rows' leftover height evenly above and below the grid, measured inside the area under the bar. Every caller (painter, pointer, chrome, glide, snapshots) gets the grid's position from `Metrics::origin(grid_area, cols)` and adds the bar height. That one function sets where the grid sits.

In hosted mode the terminal UI (`aura-ui-terminal/src/renderer/mod.rs`, `frame_layout`) gives the header no row. Panels start at grid row 0, and their top border runs through the middle of that row. Every panel ends one row above the grid's bottom: the side columns use `above_footer`, and in the chat column the input box sits over the `hud::FOOTER_ROWS = 1` footer. So the bottom borders run through the middle of row `R-2`. Borders are 1 px strokes at the cell's middle (`shapes::center`).

So the top gap is `B + t + c/2` and the bottom gap is `(s - t) + 1.5c`, where `s` is the leftover height and `t = s/2`. The top is larger by `B - c`, which is 11 px at 1x and 21 px at 2x. The `Metrics::top` doc comment still describes the layout from before the footer row existed.

Measured as I worked them out from the code (window top edge to the first panel's top stroke, and window bottom edge to the bottom stroke, default font):

| Window | Scale | Before top / bottom | After top / bottom |
|---|---|---|---|
| 1320x860 (opening size) | 1x | 48 / 37 | 43 / 42 |
| 1280x800 | 1x | 45 / 34 | 40 / 39 |
| 1440x900, 1920x1080, 2560x1440 | 1x | 50 / 39 | 45 / 44 |
| 2880x1800, 3840x2160 | 2x | 99 / 79 | 89 / 89 |

At 1x the two gaps plus the stroke always add up to an odd number, so 1 px apart is the closest whole pixels allow. The test allows exactly that.

The standalone terminal UI is already symmetric. The header takes row 0 and the panels' top border sits in row 1, so there are 1.5 rows above. The footer takes the last row and the bottom border sits in the row above it, so there are 1.5 rows below. `aura-ui-widgets` lays out neither the panels nor the bar. Only the desktop changes.

## Which gap is the reference

The rule is defined by the bottom gap: the top must match it, measured from the window's edges. It cannot stay exactly where it is, though. Rows are whole cells, so keeping the bottom gap fixed would mean pulling the grid up by the whole 11 px. At some heights that puts grid rows under the app bar, which breaks the pointer's bar/grid split, and leaves the panel border about 4 px from the bar's buttons. Instead, the grid's leftover height is split so that both gaps are equal. The panels move up about 5 px at 1x and 10 px at 2x, and the bottom gap grows by the same amount. The number of rows does not change at the default font at either scale.

## The change in `grid.rs`

- Export the row count under the panels from the terminal UI as `pub const ROWS_UNDER_PANELS: u16 = hud::FOOTER_ROWS;` in `aura-ui-terminal/src/renderer/mod.rs`, re-exported from `lib.rs`. This makes the desktop's dependency on the footer row explicit rather than a magic `1`.
- Add a private `Metrics::overhang()`: `tab_bar::height(self) - ROWS_UNDER_PANELS * cell.height`. It is how much farther the top border sits from its edge than the bottom border when the grid is centred under the bar.
- Change `Metrics::top(area)` to `((slack - overhang) / 2).max(0).floor()`, where `slack` is the area's height minus the rows. Rewrite its doc comment to state the rule: the first panel's top border is as far below the window's top edge as the panels' bottom borders, one footer row up from the grid's last row, are above its bottom edge.
- Change `Metrics::grid` so the rows leave at least `max(2 * pad, overhang)` of the height, so `top` never has to go below zero. At the default font this is still `2 * pad` and the row count is unchanged. Columns stay as they are.
- Update the `pad` field's doc: it is the least space beside and below the grid, and above the bar's boxes. Above the grid, the bar now sets the clearance: at least half a cell between the bar's boxes and the panel border.
- Rewrite `grid_fits_the_window_and_maps_points_to_cells`, which asserts the old "as far above as below inside the area" rule and `origin.y >= PAD`. It should assert the new rule over a range of heights: window gaps within 1 px of each other, `origin.y >= 0`, and the space below the grid at least `pad`. Keep the cell mapping assertions.

All callers go through `origin` and `grid`, so the painter, pointer, chrome bars, dividers, notices, canvas and glide all move together. No other file needs changing.

## Tests that pin it

- **Desktop, measured in pixels.** Add `src/shell/snapshot/gaps.rs` (plus a `mod gaps;` line in `snapshot/mod.rs`). For each window in the table, build `stage()`, `seed(false)` it and call `shell.resized(size, scale)`. Draw a frame and rasterize it with `raster::paint`, as `snapshot::support::snapshot` does. Scan the pixel column through the middle of the Agents panel (from `pane_chrome()`), starting below `tab_bar::height`. The first non-background pixel gives the top gap, and the last one gives the bottom gap. Assert the two are within 1 px, with a message that prints both. This catches drift from the desktop math, the bar height or the terminal layout.
- **Terminal UI.** Add `src/renderer/tests/edge_gaps.rs` (plus a `mod` line in `renderer/tests/mod.rs`). Render a default `App` with `render_rows_sized` at a few sizes (100x24, 120x30, 160x45). Find the first row holding a top corner (`╭` or `┌`) and the last row holding a bottom corner (`╰` or `└`). Assert there are as many rows above the top one as below the bottom one, and that the top one is below the header row.

## Checks and shipping

Run `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-desktop` and `cargo test -p aura-ui-terminal`, and `bash scripts/check_file_size.sh`, all from `repos/aura-harness`. `grid.rs` grows from 389 lines to about 420. Add `repos/aura-harness/changelog.d/<branch>.md` under `Fixed`: in the desktop window, the panels now sit as far below the window's top edge as above its bottom edge, where before there was 11 px more space on top. Then call `git_ship`.

## What could go wrong

- If the Agents panel is hidden in the seeded stage, the pixel test has no column to scan. In that case, fall back to the chat panel's column at a point left of the footer's text, or show the panel explicitly.
- The lowest ink in the agents column could come from something other than the border, such as a notice. The seeded stage has no notices, and the test message prints both gaps, so a failure would point at it straight away.
- At large fonts the overhang can exceed `2 * pad`. The grid then keeps up to a pixel more spare height, and it can lose a row in a narrow band of window heights. That is intended, so the panels never slide under the bar.
