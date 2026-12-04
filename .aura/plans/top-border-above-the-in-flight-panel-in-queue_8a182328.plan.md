---
name: Top border above the IN FLIGHT panel in QUEUE
overview: Draw a divider in the panel border's style and theme color on the row above QUEUE's pinned IN FLIGHT section, only while that section shows, so it no longer runs into the merge list above it.
created_at: 2026-12-04T06:37:51Z
author: aa6cb57123292e49cab186c54c58a9badd66876d0de3136a870ade87d133b80c
model: claude/claude-opus-5-5
machine: aura-rus340-aa6c
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: divider
  content: Add render_divider to renderer/chrome.rs (border color, joints when panel_borders)
  status: pending
- id: in-flight
  content: Reserve a row above IN FLIGHT in in_flight::draw and draw the divider; update list.rs caller
  status: pending
- id: docs
  content: Update channel_queue and in_flight docs sketches and STYLEGUIDE
  status: pending
- id: tests
  content: Add borders-on, borders-off and hidden-section tests in channel_queue_live.rs
  status: pending
- id: verify
  content: Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check
  status: pending
- id: ship
  content: Write changelog.d entry and git_ship; report merge queue observations to COO2
  status: pending
---

# Top border above the IN FLIGHT panel in QUEUE

Draw a divider in the panel border's style and theme color on the row above QUEUE's pinned IN FLIGHT section, only while that section shows, so it no longer runs into the merge list above it.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add render_divider to renderer/chrome.rs (border color, joints when panel_borders)
- [ ] Reserve a row above IN FLIGHT in in_flight::draw and draw the divider; update list.rs caller
- [ ] Update channel_queue and in_flight docs sketches and STYLEGUIDE
- [ ] Add borders-on, borders-off and hidden-section tests in channel_queue_live.rs
- [ ] Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check
- [ ] Write changelog.d entry and git_ship; report merge queue observations to COO2

<!-- end of generated header: edit below -->

## How it works today

The desktop app's merge queue view is the QUEUE tab of an open channel's side panel. The terminal renderer draws it in `crates/ui/aura-ui-terminal/src/renderer/channel_queue/`, and the desktop paints that grid, box-drawing glyphs included. The panel of active runners at the bottom is the `IN FLIGHT` section in `channel_queue/in_flight.rs`. `in_flight::draw` takes the bottom rows of the tab body (at most a third of it), draws the section's lines there, and returns the rows left above it. `list::render_list` then lays the header, the merge list and the "N older merges" note out in those rows. Nothing sits between the list and the section, so the `IN FLIGHT` heading runs straight into the last merge.

Panel borders come from `renderer/chrome.rs`. `body_block` draws them with the plain set (`─`, `│`, `├`, `┤`) in `border_color(theme)`, which is `theme.colors.faint` and changes with the day and night palettes. Each top-level panel draws with its own theme from `Theme::for_panel`, whose `panel_borders` is that panel's border toggle. Dividers inside a panel already follow one rule: the main panel's inline sections (the to-do drawer, the queue) and the input box divider keep their `─` rule whatever the toggles say, and only the joints into the side borders (`join_divider` in `renderer/input/draw.rs`) follow `panel_borders`.

## The change

- Add `render_divider(frame, (panel, inner), y, theme)` to `renderer/chrome.rs`, next to `stacked_block`. It sets `─` on every column of `inner` on row `y`, with foreground `border_color(theme)`. When `theme.panel_borders` is on, it also turns the panel's side border cells on that row (`panel.x` and `panel.right() - 1`) into `├` and `┤`. The function is about 15 lines and writes to the buffer with `cell_mut`, as `join_divider` does.
- Change `in_flight::draw` to take `(area, inner)` instead of `inner`. When the section shows, it keeps one more row: the section's lines go in the bottom `height` rows as now, the divider goes on the row right above them, and the rows returned for the list are `inner.height - height - 1` (use `saturating_sub`). The section's room check (`most < LEAST_ROWS`, `most = inner.height / 3`) stays the same. That check means the body is at least 9 rows tall whenever the section shows, so there is always room for the extra row.
- When `queue.live` is empty, or the panel is too short for the section, `draw` returns early as it does now and draws no divider. So no stray border shows when nothing is in flight.
- Update the one caller in `channel_queue/list.rs` to pass `(area, inner)`.
- Update the ASCII sketches and docs in `channel_queue/mod.rs` and `in_flight.rs` to show the rule above `IN FLIGHT`. Add one sentence to the QUEUE part of `crates/ui/aura-ui-terminal/STYLEGUIDE.md`.

On the desktop, nothing else changes. The divider row lies outside every pane view handed to the desktop, so the desktop paints it from the grid like any other border. A list band that ends right on it reaches down half a cell to the stroke, as it already does at the panel's bottom border (`paint/bands/pitch.rs`).

## Tests

Add the tests to `renderer/tests/channel_queue_live.rs`, which is 259 lines now and stays under the 500-line limit. They use the existing helpers `queue_app`, `send_queue`, `live_queue`, `queue_buffer` and `TALL`.

- With borders on (`Theme::cyber()`), the row above the `IN FLIGHT` heading is `├`, then `─` across the inside, then `┤`, spanning the side panel (`app.areas.sandbox`; if the tab draws elsewhere, use the pane area that contains the heading). Its cells' foreground is `theme.colors.faint`.
- With only the side panel's borders off (`PanelBorders::all(true).with(BorderPanel::Side, false)`), that row is still `─` across the inside, and its two border cells are blank.
- Without anything in flight, the rule is gone. Collect the rows of the panel whose inner columns are all `─`, for the same queue with and without `live`. With live merges the set must be exactly the set without them plus the row above the heading. That proves both that the divider appears and that no stray rule is left when the section hides.

Run these from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`, and `cargo test -p aura-desktop` to confirm the desktop's grid tests still pass
- `bash scripts/check_file_size.sh`

## Shipping

Start the branch with `git_start_task` ("in-flight top border"). Add a changelog entry at `repos/aura-harness/changelog.d/<branch suffix>.md` under "##### Changed", then ship with `git_ship`. RUS330, RUS334 and RUS333 are working on nearby UI. If the queue flags a conflict, most likely in `chrome.rs` with RUS334's border settings, pull main, keep their border-style or color source, and have `render_divider` read the same source that `body_block` uses.

## Decisions

- **The rule stays with the side panel's borders off; only its joints follow the toggle.** This matches how the main panel's inline sections and the input divider already behave. The section needs the separation more when there are no borders, and the color still follows the theme. To hide it with borders off instead, change one `if` in `render_divider`.
- **Plain `─` in `border_color`, not `theme.border_style`.** `body_block` ignores `border_style` today and always draws the plain set, so the divider does the same and matches the borders on screen.
- **The rule takes its own row** instead of sharing the section's third of the panel. That keeps the section's line budget and its "and N more" cut as they are.
