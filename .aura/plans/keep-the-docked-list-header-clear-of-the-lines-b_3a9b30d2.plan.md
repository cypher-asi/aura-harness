---
name: Keep the docked list header clear of the lines-below label
overview: In the desktop app, a list docked under the chat (to-do drawer, queue, plan bar) stops reaching up into the chat's bottom border while that border holds the "↓ N lines below" label, so the header with "+N more" and its icons sits a full row clear of it. The terminal layout already keeps the two on separate grid rows; tests in both front ends pin the spacing at every size.
created_at: 2026-12-05T22:42:08Z
author: c85e9070672f76f1c04a03fbade202e396c17f926eea6196663c1217d2860f21
model: claude/claude-opus-5-5
machine: aura-rus503-c85e
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: inset-rule
  content: 'Change inset in paint/bands/pitch.rs: no rise/drop into a border row holding text in the band''s columns; update docs'
  status: pending
- id: unit-test
  content: Add label-row rise/drop cases to paint/bands/tests/strokes.rs
  status: pending
- id: stage-tests
  content: 'Add shell/pointer/tests/lines_below_clear.rs: drawer open/folded, queue, short window, end-of-chat rise kept'
  status: pending
- id: terminal-tests
  content: 'Add renderer/tests/lines_below_clear.rs in aura-ui-terminal: separate rows at every height'
  status: pending
- id: docs
  content: Note the rule in rims.rs module doc and STYLEGUIDE.md
  status: pending
- id: gates
  content: Run fmt, clippy -D warnings, tests for aura-desktop and aura-ui-terminal, check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# Keep the docked list header clear of the lines-below label

In the desktop app, a list docked under the chat (to-do drawer, queue, plan bar) stops reaching up into the chat's bottom border while that border holds the "↓ N lines below" label, so the header with "+N more" and its icons sits a full row clear of it. The terminal layout already keeps the two on separate grid rows; tests in both front ends pin the spacing at every size.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Change inset in paint/bands/pitch.rs: no rise/drop into a border row holding text in the band's columns; update docs
- [ ] Add label-row rise/drop cases to paint/bands/tests/strokes.rs
- [ ] Add shell/pointer/tests/lines_below_clear.rs: drawer open/folded, queue, short window, end-of-chat rise kept
- [ ] Add renderer/tests/lines_below_clear.rs in aura-ui-terminal: separate rows at every height
- [ ] Note the rule in rims.rs module doc and STYLEGUIDE.md
- [ ] Run fmt, clippy -D warnings, tests for aura-desktop and aura-ui-terminal, check_file_size.sh
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## Why they collide today

`render_lines_below_hint` (`aura-ui-terminal/src/renderer/chat_panel/mod.rs`) writes `↓ N lines below` right-aligned onto the chat panel's bottom border row. Each docked list under the chat (to-do drawer, bench, queue, plan bar) has no top border of its own. That border is the line above it, so its header ("▾ TO-DO … +10 more ⤢ —") is on the very next grid row, right-aligned under the label.

In the terminal these are two separate grid rows: the label is on the ruled line and the header is under it. Nothing overlaps there.

The desktop paints docked lists as bands at the taller list pitch. In `aura-desktop/src/paint/bands/pitch.rs`, `inset` gives a band a **rise** of half a cell whenever the row above its first column is a horizontal border, so the band starts on the stroke in the middle of that row. The header row (27 px at a 14 px font) therefore starts about 9 px up inside the border row. The label is a full grid cell centred on the stroke, so its glyphs end almost exactly where the header's glyphs start. That is the near-overlap in the user's screenshot. The chat side already handles this: `chat/rims.rs` keeps the chat out of the label's columns. The band side does not.

## The fix: text on a border keeps the band out

Change `inset` in `paint/bands/pitch.rs` so a band reaches into the border row above it (rise) or below it (drop) only when that row is a plain rule across the band's columns. A row is plain when its cell at the band's first column is a horizontal box character (today's `hbar` check), and every cell in `band.columns` is either blank or a box-drawing character (U+2500 to U+257F, so the junctions `join_divider` draws still count as rule). Any other cell is text, such as the label, and the band then starts under that row, at the row's bottom edge.

- Every consumer goes through `RowPitch::of`, so painting, pointer mapping (`cell_in_bands`), `row_top` for fold slides, and the pinned row all follow without further changes.
- When the chat is scrolled to its end, the label is gone and the band rises to the stroke as before. The look of each list drawer is unchanged in that case.
- When the label shows, the drawer gives up the half cell it lost. Its header keeps its 27 px lead height, and the item lines below it share what is left. The terminal sized the drawer for two rises, so in the worst case (header plus one two-line entry) a line goes from 23 px to 18.5 px. That is still taller than a grid row, so no text is clipped. The header moves down about 9 px when the label appears. This is the room the task asks for.
- The same rule applies at the foot. That mirrors the chat's rims and covers any titled border under a band. If an existing desktop test turns out to depend on a band reaching into a titled border at its foot, restrict the rule to the rise and say so in the report.

Update the doc comments of `inset`, the `pitch.rs` module doc and the `rims.rs` module doc, which should note that the list under the label keeps clear of it too. Also update the sentence about `↓ N lines below` near line 1311 of `aura-ui-terminal/STYLEGUIDE.md`, so the rule is written down once.

## Terminal

No layout change. Moving the label into the chat body would break the chat's full-bleed bottom, which `chat_edge_gaps.rs` pins. Taking a chat row would shrink the chat. Tests pin the current separation instead.

## Tests

Desktop unit test, in `paint/bands/tests/strokes.rs`:
- A boxed band whose top border row holds a label starts at the bottom of that row, with no rise. The same band under a plain rule still starts a pixel under the stroke. A label on the foot row likewise stops the drop.

Desktop stage tests, in a new `shell/pointer/tests/lines_below_clear.rs` with a `mod` line in `shell/pointer/tests/mod.rs`, reusing `native_edges::with_notes(true)` and `crate::paint::band_row_span`:
- With the to-do drawer docked and the chat scrolled up, the label is on the chat's bottom border row. The drawer band's first row is painted at or below the bottom of that grid row. Scanning the label's columns in the window pixels, at least one blank pixel row separates the label's ink from the header's ink.
- At the chat's end (no label), the drawer band still rises to the stroke, which pins the unchanged look.
- The same separation holds with the drawer folded to its header, with the queue panel docked directly under the chat instead of the drawer, and in a short window where the chat keeps its minimum rows, if the stage can be sized.

Terminal tests, in a new `aura-ui-terminal/src/renderer/tests/lines_below_clear.rs` with a `mod` line in `renderer/tests/mod.rs`:
- These are table-driven over terminal heights (from the shortest that still shows the chat up to 40 rows) and over the docked list: an open to-do drawer, a folded to-do drawer and the queue panel. With the chat scrolled up, the label is on the chat's bottom border row, the list's header (with `+N more` when entries are hidden) is on the next row, the two never share a row, and the label's columns on the header row still hold the header's text, not the label.

## Gates and shipping

Run these from `repos/aura-harness`:
- `cargo fmt --all`
- `cargo clippy -p aura-desktop -p aura-ui-terminal --all-targets -- -D warnings`
- `cargo test -p aura-desktop` and `cargo test -p aura-ui-terminal`
- `bash scripts/check_file_size.sh`

Write the changelog entry in `repos/aura-harness/changelog.d/<branch suffix>.md`, then call `git_ship`.

The files touched are not on the zui allowlist (`tests/it/zui_only/allowlist.rs` lists `paint/bands.rs` for batch 7, not `bands/pitch.rs`). The queue panel's renderer files are not edited, so this needs no coordination with RUS494.

## Decisions

- The desktop fix lives in the band painter's reach rule, not in moving the label. This keeps the label where users know it in both front ends.
- The drawer content shifting down by half a cell while the label shows is accepted. It is the spacing the task asks for.
- The terminal layout stays as is and only gains tests, because there the label and the header already sit on separate rows.
