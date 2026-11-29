---
name: List rows not vertically centred
overview: 'Fix the desktop regression from #174. Stretched list rows are cached without their height, so a row first painted at one list pitch is reused at another, and its text, glyphs and highlight then sit off-centre. The fix keys the cache by row height and gives the stretched-row geometry one home. Pixel tests that fail on current main pin it down. Ships as its own PR ahead of the channel reorder.'
created_at: 2026-11-29T01:31:02Z
author: 6d00d1a1b2ac94f72d6344359aa941e8438c07275f6a08083424c82b71a03a31
model: claude/claude-opus-5-5
machine: aura-rus206-6d00
todos:
- id: pitch
  content: 'RowPitch in paint/bands.rs: line height, line top, stretched metrics; used by paint_band_piece and cell_in_bands'
  status: pending
- id: cache
  content: Painter::tall_rows keyed by line height (map of RowCache), finished per frame and cleared on basis change
  status: pending
- id: tests
  content: 'Pixel tests: text, dot, spinner, badge centred within 1 px at both pitches and orders; highlight exact; clicks; cache rebuild'
  status: pending
- id: verify
  content: Confirm the tests fail on origin/main and pass with the fix; existing desktop tests green
  status: pending
- id: ship
  content: 'Changelog, fmt/clippy/size/tests, push after or on top of #178, PR, report to COO2'
  status: pending
---

# List rows not vertically centred

Fix the desktop regression from #174. Stretched list rows are cached without their height, so a row first painted at one list pitch is reused at another, and its text, glyphs and highlight then sit off-centre. The fix keys the cache by row height and gives the stretched-row geometry one home. Pixel tests that fail on current main pin it down. Ships as its own PR ahead of the channel reorder.

## Todos

- [ ] RowPitch in paint/bands.rs: line height, line top, stretched metrics; used by paint_band_piece and cell_in_bands
- [ ] Painter::tall_rows keyed by line height (map of RowCache), finished per frame and cleared on basis change
- [ ] Pixel tests: text, dot, spinner, badge centred within 1 px at both pitches and orders; highlight exact; clicks; cache rebuild
- [ ] Confirm the tests fail on origin/main and pass with the fix; existing desktop tests green
- [ ] Changelog, fmt/clippy/size/tests, push after or on top of #178, PR, report to COO2

<!-- end of generated header: edit below -->

## What I found

I measured the painted quads in aura-desktop, row by row. When a band is painted alone, everything in it is already centred, so drawing a single stretched row is not the bug:
- **Single-line row, 27 px at the 14 pt font:**
  - text glyphs at y 8..18, folder icon 6..21, `+` 10..17;
  - every centre lands on 13.5, give or take 0.5 px;
  - the highlight runs 0..27.
- **Two-line BENCH item, 23 px per line:** the name at 6..16, the `●` at 7..16, both centred on 11.5. The highlight runs 0..23 and 23..46.

Cosmic-text centres a run in its line height, and built-in shapes scale to the cell they are given. Both get the stretched cell, because `paint_band_piece` builds a `Brush` whose `metrics.cell.height` is the band's `tall`.

**The cause** is the row cache. `Painter::tall_rows` is a `RowCache`, keyed by the piece's start column and its cells only. Before #174 there was one stretched height (1.3 rows), so that was enough. Since #174 there are two:
- 27 px for single-line lists;
- 23 px a line for two-line items: a channel's MEMBERS and HISTORY, BENCH, WORKFLOWS.

A piece with the same cells painted at one height is reused at the other. A probe confirms it: a row painted in a 27 px band, then in a 23 px band, keeps its 27 px quads. Its background stays 27 tall, and its text and glyphs sit 2 px low. The other way round, they sit 2 px high and the highlight falls 4 px short.

This happens wherever the same row content meets both pitches, and the cache keeps up to 4096 rows across frames:
- blank rows and border-only rows;
- the left panel switching between CHANNELS or PROJECTS and BENCH or WORKFLOWS;
- the side panel switching between the Kernel lists and a channel's MEMBERS or HISTORY;
- a spinner's frames, which recur.

The bad pieces reach every element the user listed: text, dots, spinners, badges, fold arrows and highlights. They are all quads of the cached piece.

The terminal is untouched. Its bands stay empty at the default pitch, and nothing here is in aura-ui-terminal.

## The fix

All changes are in `aura-desktop/src/paint/`.

- **One home for stretched-row geometry.** A small `RowPitch` in `paint/bands.rs` gives a band its `line` (pixels per line), the line's top within the band, and the stretched `Metrics` for its brush.
  - `paint_band_piece` uses it for every line's offset.
  - `cell_in_bands` maps the pointer back through the same `RowPitch`, so painting and hit-testing cannot drift apart.
  - Text, built-in glyphs, sketched icons and spinners, chips and badges, underlines and the highlight are all drawn by the one stretched brush, so the centre is computed in one place.
- **The cache knows the height.** `Painter::tall_rows` becomes a cache per line height, a small `BTreeMap<u16, RowCache>`. A piece is only reused at the height it was built for.
  - Each map is finished every frame, and caches unused for a frame are dropped.
  - All of them are cleared when the font basis changes, as the single cache is today.
  - The grid's `rows` cache is unchanged.

## Tests

The new tests go in `paint/bands/tests.rs`, or in a new `paint/bands/centring.rs` test module if that file nears 500 lines. They use one `Painter` painting a band at one pitch, then the same cells at the other, as switching panels does. On current main the second paint fails.

- **Centring:**
  - a single-line row at 27 px and a two-line item at 23 px a line, each holding the text `H`, a status dot `●`, a spinner `◐` and the badge `(P) ☁`;
  - each element's vertical centre within 1 px of its line's centre, at both pitches and in both orders;
  - for the two-line item, both lines checked.
- **The highlight:** the row's selection background covers its line exactly, from its top to `top + line` with no overhang, so it sits symmetrically around the text.
- **Clicks:** `cell_in_bands` maps a pixel near the top and one near the bottom of each line, single-line and both lines of a two-line item, to that line's grid row.
- **The cache:** a piece painted at 27 then at 23 builds anew, its background 23 tall.
- **Checks:** I'll confirm the new tests fail on `origin/main`, by stashing the fix, and pass with it. The existing pointer tests, including the taller-row click and channel drag, stay green.

## Checks and shipping

- This ships on its own, cut from `origin/main`, ahead of #178, which stays as it is.
- I'll run fmt, clippy on the touched files, the file-size check, and tests for aura-desktop and aura-ui-terminal. aura-ui-terminal is unchanged, so its run checks that the terminal still behaves.
- The fragment is `changelog.d/list-row-centring-rus206.md`.
- The branch content goes to `aura/channels-ui-polish-batch-rus206`, the one branch this machine pushes. #178 is still open on that branch, so I'll wait until #178 merges before pushing. Pushing first would mix the two PRs. If #178 is still in the queue when the fix is ready, I'll stack the fix on #178's head, so the open PR carries both, and say so.
- I'll report the cause, the PR link and the merge commit to COO2, then carry on with the reorder.
