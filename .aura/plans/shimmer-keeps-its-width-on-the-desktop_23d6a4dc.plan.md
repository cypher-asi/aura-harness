---
name: Shimmer keeps its width on the desktop
overview: The desktop painter shapes each colour of a shimmering content-face label as its own piece of proportional text, so kerning and rounding change from frame to frame and the line bounces. Shape each content run once per face and colour the glyphs afterwards, so colour can never move text, and prove it with a frame-by-frame test.
created_at: 2026-12-04T07:14:26Z
author: 2f1f334994c075e78c7d7b3635257f2747996294220c797a890b8292576d6039
model: claude/claude-opus-5-5
machine: aura-rus346-2f1f
todos:
- id: start
  content: git_start_task for the shimmer width fix
  status: pending
- id: test-first
  content: Add paint/tests/content.rs frame-by-frame layout test and confirm it fails on the old painter
  status: pending
- id: write-each
  content: Add TextSystem::write_each with glyph byte offsets; write delegates to it
  status: pending
- id: content-run
  content: Move content_run into brush/content.rs and shape per face segment, colouring glyphs per ink
  status: pending
- id: widget-test
  content: 'Add shimmer.rs test: every frame keeps plain width and style apart from colour'
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, tests for aura-desktop and aura-ui-widgets, check_file_size.sh
  status: pending
- id: ship
  content: Write changelog.d fragment and git_ship
  status: pending
---

# Shimmer keeps its width on the desktop

The desktop painter shapes each colour of a shimmering content-face label as its own piece of proportional text, so kerning and rounding change from frame to frame and the line bounces. Shape each content run once per face and colour the glyphs afterwards, so colour can never move text, and prove it with a frame-by-frame test.

## Todos

- [ ] git_start_task for the shimmer width fix
- [ ] Add paint/tests/content.rs frame-by-frame layout test and confirm it fails on the old painter
- [ ] Add TextSystem::write_each with glyph byte offsets; write delegates to it
- [ ] Move content_run into brush/content.rs and shape per face segment, colouring glyphs per ink
- [ ] Add shimmer.rs test: every frame keeps plain width and style apart from colour
- [ ] Run fmt, clippy -D warnings, tests for aura-desktop and aura-ui-widgets, check_file_size.sh
- [ ] Write changelog.d fragment and git_ship

<!-- end of generated header: edit below -->

## Why the TO-DO header bounces

The header's "Working on 1 active · 1 done" is built by `count_spans` in `crates/ui/aura-ui-terminal/src/renderer/todo_drawer/rows.rs`. "Working" goes through `shimmer_spans` (`crates/ui/aura-ui-widgets/src/animation/shimmer.rs`) with the content-face style, whose underline colour carries `CONTENT_MARK`. That keeps it out of the held path (one span, retouched by the desktop), so on every frame it comes back as several spans of different foreground colours. The spans are fine for the terminal: same characters, same cells, no bold, only the foreground changes.

The desktop is where it goes wrong. `Brush::content_run` in `crates/surface/aura-desktop/src/paint/brush/prose.rs` draws a content run in the proportional sans face, one piece per distinct `Look`. Each piece is measured with `run_width` and shaped on its own, and the next piece starts where the last one's measured width ended. A colour change therefore cuts the text: kerning across the cut (the W and o of "Working" are a classic kerning pair) is lost, `run_width` of a piece includes its kern against a measuring bar, and sub-pixel positions round differently. As the band moves, the cuts move, so every frame lays "Working" out to a slightly different width, and " on 1 active · 1 done" after it shifts. The monospace grid path (`Brush::cells`) places each piece at its column, so it never drifts; prose rows carry no shimmer today.

## The fix: shape once per face, colour per glyph

Colour must never decide where glyphs go. In `content_run`, cells are grouped into segments that share what shaping depends on, the face (bold and italic), instead of the whole look. Inside a segment, each change of look starts an "ink": the byte its text starts at and the look (with `at_sweep` applied at its first column, as today). The segment is measured, ellipsized when too wide and shaped as one string, exactly as one piece was before. Each glyph quad then takes its colour from the ink its byte falls in; a hidden ink drops its glyphs; an ink that is part of a held shimmer tags its glyphs with `Motion::Shimmer`, its index counted in characters from the ink's start, the same numbering `tag_shimmer` uses. Underline and strike are drawn per ink from the shaped x of its first glyph to the next ink's (or the segment's end).

Because a plain label and a shimmering one now go through the same single shaping, every frame puts every glyph at the same pixels as the frame with no shimmer, for this header and for any other content-face text that mixes colours.

- `crates/surface/aura-desktop/src/text/mod.rs`: add `TextSystem::write_each(label, at, each: impl FnMut(Quad, usize))`, which hands each glyph quad over with the byte its `LayoutGlyph::start` points at. `write` becomes `write_each` pushing every quad, so its behaviour is unchanged.
- New `crates/surface/aura-desktop/src/paint/brush/content.rs`: `content_run` and `ellipsized` move here from `prose.rs`, rewritten around segments and inks as above, with small helpers (collect a segment's text and inks, colour a quad by ink, draw each ink's decorations) so no function passes 50 lines. `prose.rs` keeps only prose rows and its module doc drops the content-run half. `brush/mod.rs` declares the module.
- The safe default kept: prose rows (`Brush::prose`) are left as they are, since nothing shimmers in them and their code chips split runs for other reasons.

## Tests

The desktop test is the one that proves the bug, so it is written and run against the old painter first to watch it fail, then the fix makes it pass.

- New `crates/surface/aura-desktop/src/paint/tests/content.rs` (with `mod content;` in `tests/mod.rs`, which is already 446 lines). It writes "Working" from `shimmer_spans` (muted to foreground) followed by " on 1 active" in muted on row 0, marks it as one `ContentRun`, and paints it with a fresh `Painter` per frame over a full pass and its rest (`0..shimmer_pass_frames + 4`). For every frame, the glyph quads' `x, y, w, h, u, v` must equal those of the same line painted without shimmer. A second test checks the colour still moves: on a frame where the band sits on the first letter, that glyph is not the base colour, and with no shimmer every glyph of "Working" is.
- In `shimmer.rs` (the terminal side), a test that on every frame, held and not held, the spans' total display width equals the plain text's and every span's style is the given one with only the foreground (and, held, the mark colours) changed, using a bold style with an underline colour so nothing else can slip in. This guards the shared shimmer against ever adding weight or cells.

## Checks and shipping

From `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-desktop -p aura-ui-widgets --all-targets -- -D warnings`, `cargo test -p aura-desktop` and `cargo test -p aura-ui-widgets`, and `bash scripts/check_file_size.sh`. A changelog fragment goes in `repos/aura-harness/changelog.d/shimmer-text-must-not-change-width-rus346.md` under Fixed. Then `git_ship`.

## What could go wrong

Ligatures could merge two characters of different inks into one glyph; it takes the ink of its first byte, which is harmless. If the bundled sans face happened to have no kerning on the test's pairs the new test might pass on the old code; the builder checks it fails first and, if not, adds a pair that kerns in the bundled face (such as "AV" or "To") to the label.
