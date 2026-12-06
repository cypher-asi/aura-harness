---
name: 'Desktop drawer hover: find and fix the text shift'
overview: 'Find why hovering a row in the desktop app''s to-do or queue panel moves its text, fix it so a hover only changes the fill, and add tests that fail without the fix. One cause is already known from the code: a hovered queued message is cut shorter to make room for its actions. The to-do panel gets an exact glyph-position check at real display scales.'
created_at: 2026-12-05T04:39:43Z
author: 8a95f1eb53cb1afc7cb7e1d8f193d160c0877ec4dc7caa382cbb6904ea6d81f2
model: claude/claude-opus-5-5
machine: aura-rus442-8a95
todos:
- id: harness
  content: Start a fresh branch; add exact glyph-quad hover harness (scales 1/1.25/1.5/2) replacing the loose ink check
  status: pending
- id: cover-rows
  content: Cover every to-do and queue row kind in the harness, plus a TUI queue-panel hover test
  status: pending
- id: fix-queue
  content: 'Fix the queue headline: constant text_width with actions'' columns reserved at rest'
  status: pending
- id: fix-todo
  content: Fix any to-do row the harness catches (fill only); message RUS447/RUS444 if in their files
  status: pending
- id: docs
  content: Update design-system.md note and add a changelog fragment
  status: pending
- id: ship
  content: fmt, clippy -D warnings, file-size, aura-ui-terminal + aura-desktop tests; git_ship
  status: pending
---

# Desktop drawer hover: find and fix the text shift

Find why hovering a row in the desktop app's to-do or queue panel moves its text, fix it so a hover only changes the fill, and add tests that fail without the fix. One cause is already known from the code: a hovered queued message is cut shorter to make room for its actions. The to-do panel gets an exact glyph-position check at real display scales.

## Todos

- [ ] Start a fresh branch; add exact glyph-quad hover harness (scales 1/1.25/1.5/2) replacing the loose ink check
- [ ] Cover every to-do and queue row kind in the harness, plus a TUI queue-panel hover test
- [ ] Fix the queue headline: constant text_width with actions' columns reserved at rest
- [ ] Fix any to-do row the harness catches (fill only); message RUS447/RUS444 if in their files
- [ ] Update design-system.md note and add a changelog fragment
- [ ] fmt, clippy -D warnings, file-size, aura-ui-terminal + aura-desktop tests; git_ship

<!-- end of generated header: edit below -->

## What the earlier tests missed

My merged tests (`aura-desktop` `shell/pointer/tests/todo_hover_steady.rs`, `aura-ui-terminal` `renderer/tests/todo_drawer_hover.rs`) left four gaps:

- **Pixel tolerance.** The desktop test compares where ink starts and ends on each pixel row, and lets each end move by 1 to 2 px. It also accepts one vanished row and one new row. A one-pixel shift, the likeliest kind from sub-pixel rounding, passes. Its first run reported exactly that: the detail row's left edge moved from 370 to 371 px on every pixel row. I put that down to contrast and loosened the test. That may have been the bug.
- **Scale.** Every desktop test runs at scale 1.0. The real window runs at its monitor's scale (1.25, 1.5 or 2.0 through `Shell::resized`), so the cell width and the row heights in the drawer's band are fractional there.
- **The queue panel in the terminal UI.** The terminal-UI test covers only the to-do drawer. The desktop queue test used two short messages and measured only their own columns.
- **Rows never covered.** No test had a turn running (the shimmering `Working on N active` header and spinning merges), long or wrapped queued messages, the opened Finished list, or a maximized drawer.

## The known cause: hovered queued messages are cut shorter

Reading `renderer/queue_panel/mod.rs::render_entry` shows a real layout change on hover. A hovered or selected entry shows `→ Send Now  ✎  ✕` on its first row, so `text_width` drops from `width - lead - ROW_INSET` to `width - lead - (ACTIONS_WIDTH + 1)`. The headline is then `truncate`d shorter. Any message longer than the room left gets re-cut with `…` under the pointer. On the desktop that text is set in the proportional face, so its end visibly jumps.

The fix keeps the headline's width the same in every state. The headline is always cut as if the actions were there, so `text_width` is computed once from `ACTIONS_WIDTH`, whether or not the actions are drawn. At rest those columns are blank, where the actions appear. This costs a long message about 20 columns at rest. That beats text that jumps, and it matches how the to-do header keeps `less` in the `+N more` cell so nothing beside it moves. I'll record it as a decision in the changelog.

## Finding any to-do panel cause: exact glyph positions

A new desktop test compares glyph quads, not thresholded pixels. It takes the scene from `stage.shell.frame(now)` and keeps the glyph quads (`Fill::Mask` and `Fill::Image`) inside a row's pixel span. Each glyph's `x`, `y`, `w`, `h` and atlas `u`, `v` must be identical with the pointer off the row and on it. Colour may differ; position and glyph may not. This replaces the loose ink-profile check in `todo_hover_steady.rs`. The file keeps its ink helper only for the "it is lit" assertion.

The test runs each case at scales 1.0, 1.25, 1.5 and 2.0 (`stage.shell.resized(size, scale)`), and at two window sizes. It points at several spots in a row: the text, the detail row, the icon, the blank right end, and near row boundaries. Every row kind is covered:

- **To-do panel rows:** an item with an openable assignee (the only items that light), a wrapped item, a merge under test, a waiting merge, the header (idle, and during a turn with the shimmer), `+N more`, and "Finished to-dos" folded and open, with closed items and landed merges under it. The maximized drawer and the scrolled drawer are covered too.
- **Queue panel rows:** a short message, a long message (the known cause), a notice, a command, the header and `Show less`.

A terminal-UI test is added next to `todo_drawer_hover.rs` for the queue panel. With the pointer on an entry, every cell left of where the actions begin keeps its symbol and content run.

## Fixing what else the test finds

If the to-do rows fail at some scale, the fix goes where the diff points. Only the fill may change, never where text is set. These are the suspects from reading the desktop paint path, in order:

1. Content runs dropped to the monospace grid when their cells don't share one background (`paint/brush/mod.rs::grid_content`).
2. `room_after` and the ellipsis cut in `brush/content.rs`.
3. Covered band cells painted unstretched (`ListBand::cover`, `paint_band_piece`).
4. The stretched-row cache key (`pitch.key`) reusing a piece built for another row height.

RUS447 is changing `paint/bands/pitch.rs` (`RowPitch::of`) and RUS444 the menu paint path. If the cause is in either, I'll message them before editing.

If no to-do row fails at any scale after this, I'll report exactly what was ruled out. The screenshot then needs to show the row hovered and not hovered, the display scale, and whether a turn was running.

## Tests that fail without the fix

- The long queued message test fails before the `text_width` change, in the terminal UI (cells left of the actions change) and on the desktop (glyph quads move).
- Any to-do cause found gets its own failing case in the same harness.

## Wrap-up

The design-system line I added earlier says a hovered drawer row only changes its fill. It gets a note that the queue's actions take columns reserved at rest. A changelog fragment, fmt, clippy with `-D warnings`, the file-size check (only files I touch), and the `aura-ui-terminal` and `aura-desktop` tests follow, and the branch ships through the merge queue on a fresh branch from `git_start_task`.
