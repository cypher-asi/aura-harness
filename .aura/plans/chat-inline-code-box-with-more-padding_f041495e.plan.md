---
name: Chat inline code box with more padding
overview: 'Bring back the code-block gray behind inline code (not identifiers): the desktop chat draws a rounded box with 4px of room above the capitals and below the baseline, and the terminal fills the cells. The fenced code box also gets a full row of padding at the bottom to match its label row at the top. The docs record that this reverses the Dec 4 no-shade decision at the user''s request.'
created_at: 2026-12-06T04:03:58Z
author: d1ac083f150839cc424027b64385639e0895c0797727484564cbf5178528fbf0
model: claude/claude-opus-5-5
machine: aura-rus574-d1ac
todos:
- id: start
  content: git_start_task for the chat inline code box
  status: pending
- id: token
  content: Add design::inline_code and use it in markdown code_style; update terminal tests
  status: pending
- id: theme
  content: Add inline_code_box and chat_line to desktop theme.rs with tests
  status: pending
- id: spans
  content: Add boxed to RichSpan/LaidSpan, rich_spans sets it; Spacing::message line
  status: pending
- id: paint
  content: New chat/inline_code.rs boxes, called from Cursor::write; prose/list/notice use message metrics
  status: pending
- id: fenced
  content: Fenced code box bottom padding a full row in chat/code.rs
  status: pending
- id: tests
  content: chat/code_look_tests.rs for padding, gaps, separate runs, identifiers, fenced box
  status: pending
- id: goldens
  content: Re-bless chat goldens and confirm only chat-* PNGs changed
  status: pending
- id: docs
  content: Update STYLEGUIDE.md, design-system.md and add changelog.d entry
  status: pending
- id: checks
  content: fmt, clippy -D warnings, file-size check, crate tests, then git_ship
  status: pending
---

# Chat inline code box with more padding

Bring back the code-block gray behind inline code (not identifiers): the desktop chat draws a rounded box with 4px of room above the capitals and below the baseline, and the terminal fills the cells. The fenced code box also gets a full row of padding at the bottom to match its label row at the top. The docs record that this reverses the Dec 4 no-shade decision at the user's request.

## Todos

- [ ] git_start_task for the chat inline code box
- [ ] Add design::inline_code and use it in markdown code_style; update terminal tests
- [ ] Add inline_code_box and chat_line to desktop theme.rs with tests
- [ ] Add boxed to RichSpan/LaidSpan, rich_spans sets it; Spacing::message line
- [ ] New chat/inline_code.rs boxes, called from Cursor::write; prose/list/notice use message metrics
- [ ] Fenced code box bottom padding a full row in chat/code.rs
- [ ] chat/code_look_tests.rs for padding, gaps, separate runs, identifiers, fenced box
- [ ] Re-bless chat goldens and confirm only chat-* PNGs changed
- [ ] Update STYLEGUIDE.md, design-system.md and add changelog.d entry
- [ ] fmt, clippy -D warnings, file-size check, crate tests, then git_ship

<!-- end of generated header: edit below -->

## How it works today

Since commit 86049b6599 (Dec 4), inline code and identifiers in chat prose are both `design::terminal_text`: the monospace terminal face in the secondary gray, with no background. In the terminal, `code_style` in `crates/ui/aura-ui-terminal/src/renderer/markdown/inline.rs` returns exactly that. The doc hands each span to the desktop as a `SpanStyle`, with `code` set from the terminal mark and `bg` copied from the style. Today `bg` is always `None` for code.

The desktop chat is the native painter in `crates/surface/aura-desktop/src/chat/`. Prose goes through `Cursor::prose` and `Cursor::write` in `block.rs`, and each line is laid out by cosmic-text at the prose size (15.4px at the default 14pt) with an 18px line (`Spacing::line`, the grid's cell height). The Dec 4 commit removed `code_shades` from `Cursor::write`. That function drew a 16px box from the line's top +1 to its bottom −1. The `chip` fallback in `paint/brush/mod.rs`, sized by `theme::code_reach`, only serves grid prose rows (plan doc, channel welcome). With a background on inline code it draws chips there again, as it did before Dec 4. I am leaving it unchanged.

The fenced code box in `chat/code.rs` has a full row on top for the language label and the copy button. Its bottom edge is at `self.y + space.cell_w / 2.0`, about 4px below the last line.

## Decisions

- **Only backtick inline code gets the box.** Identifiers that are also terminal text (paths, hashes, agent codes) stay unshaded. A new token, `design::inline_code(theme, rest)`, sets `terminal_text` plus `bg(theme.colors.surface)`, which is the gray the desktop's code box uses (`ChatColors::surface`).
- **Where the 4px padding is measured from.** It is 4px above the code's capitals (Geist Mono's cap height, 0.71 em of the size the code is set at) and 4px below its baseline. That is CSS's cap/alphabetic text box. Descenders sit inside the bottom padding. Both values scale with `font_size / DEFAULT_FONT_SIZE`. The sides get 2px (the pre-Dec 4 value), also scaled, and the box has a 3px corner radius.
- **The line has to grow by 2px, not 1.** At 14pt the box is about 18.9px tall (10.9 of capitals plus 8 of padding). Chat prose lines are 18px apart. One extra pixel would leave boxes on adjacent lines touching once their edges round to whole pixels. So the chat's message line height is the smallest whole number that keeps at least a 1px gap: `max(cell_h, ceil(box) + 1)`, which is 20px at 14pt. This applies only to message prose in the native chat. The grid, the chat input (`chat/input.rs`, where RUS572 works), headers, attachments, `Element::Space`, code blocks and the plan card keep `Spacing::line`. I'll post this in the channel since the brief allowed only one pixel.
- **Fenced code bottom padding equals its top.** The box ends a full `space.line` below the last code line, matching the label and copy-button row above the first line.
- **The terminal fills inline code cells with `surface`.** Cells are whole rows there, so no padding is involved.

## Changes

Terminal and design token:
- In `crates/ui/aura-ui-widgets/src/design.rs`, add `inline_code(theme, rest)`. Keep `terminal_text` unshaded for identifiers. Its test's message becomes "identifiers have no shade". Add a test that `inline_code` is terminal text on `surface`.
- In `renderer/markdown/inline.rs`, make `code_style` use `design::inline_code` and update its doc comment.
- In `renderer/markdown/tests/inline.rs`, line 28 asserts `bg == Some(surface)`. The identifiers test also asserts that identifiers keep `bg == None`.
- In `renderer/tests/agent_code_links.rs`, line 65 becomes `assert_eq!(…bg, surface)` for backticked `RUS207`.

Desktop geometry, in `crates/surface/aura-desktop/src/theme.rs`:
- Add the constants `CODE_PAD_PX = 4.0`, `CODE_SIDE_PX = 2.0` and `MONO_CAP_EM = 0.71`, each with a comment on why.
- Add `pub fn inline_code_box(font_size) -> (above, below, side)`. Here `above = MONO_CAP_EM * prose_size + pad` and `below = pad`.
- Add `pub fn chat_line(font_size) -> f32`, computed as `max(cell_size.height, ceil(above + below) + 1)`.
- Add a small `#[cfg(test)]` module covering three things: 4px at 14pt, padding doubling at 28pt, and for every size from `MIN_FONT_SIZE` to `MAX_FONT_SIZE`, boxes on adjacent lines staying at least 1px apart while the line grows no more than needed.

Desktop spans and spacing:
- In `text/rich/mod.rs`, add `boxed: bool` to `RichSpan` and `LaidSpan`, copied across in `from_buffer`. Update the constructors in `chat/look.rs` (`plain` sets false; `rich_spans` sets `span.style.code && span.style.bg.is_some()`), `chat/layout.rs` tests and `text/rich/tests.rs`. `header.rs` already uses `..plain(..)`.
- In `chat/look.rs`, add `message_line` to `Spacing` (from `theme::chat_line`) and a `Spacing::message(width)` that returns `RichMetrics` using that line. Add a unit test that `rich_spans` boxes a code span with a shade, and does not box identifiers (code without bg) or plain text.
- In `chat/block.rs`, `Cursor::prose` and the list mark in `Cursor::list` use `space.message(..)`. In `chat/notice.rs`, the notice label does too, so marks and labels share the words' baseline.

Desktop painting, in a new `chat/inline_code.rs` (`block.rs` is at 442 lines):
- `boxed_runs(layout, line) -> Vec<(f32, f32)>` returns the left and right of each run of consecutive boxed glyphs on a line. It trims whitespace-only glyphs at a run's ends, so two code spans on one line get two boxes and a wrapped span's trailing space gets none.
- `Cursor::inline_code_boxes(layout, at)` pushes one `zui_paint::rgba_quad` per run into `out.under` in `colors.surface` with radius 3. Each box spans x from `left - side` to `right + side`, and y from `round(baseline - above)` to `round(baseline + below)`. `Cursor::write` calls it just before `write_rich`, which adds one line to `block.rs`.
- Register the module in `chat/mod.rs`, along with a `#[cfg(test)] mod code_look_tests;`. `chat/tests.rs` is at 499 lines.

Fenced code, in `chat/code.rs`:
- `let bottom = self.y + space.line;`, and update the doc comment.

## Tests

The new file `chat/code_look_tests.rs` uses `tests::hosted` and `tests::paint`.
- `Run `gh auth login` first` gets one rounded `surface` box. Every glyph of the code lies inside it, with at least 3px between the box and the tallest glyph's top, and at least 3px between the box and the baseline (the bottom of the non-descender glyphs), allowing for rounding.
- A paragraph narrow enough that inline code lands on two adjacent lines gives boxes at least 1px apart.
- "`a` and `b`" gives two boxes, and `src/lib.rs` written as plain prose gives none.
- A fenced block of one line has a box of height `space.line * 3` (label row, code row, bottom row), so the bottom padding equals the top.

The chat pixel goldens (`src/golden/chat-*.png`) change on purpose. Re-bless them with `AURA_DESKTOP_BLESS=1 cargo test -p aura-desktop golden_tests`, then check with `git status` that no other golden moved. `chat/tests.rs` line 139 already counts an inline code box among the rounded quads.

## Docs and changelog

- In `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, update **Replies** and **Identifiers**. Inline code is terminal text on the code box's gray (`design::inline_code`), and the desktop box has 4px above the capitals and below the baseline, with chat prose lines grown to keep boxes apart. Identifiers keep no shade. Add a note that this reverses the Dec 4 (86049b6599) no-shade decision at the user's request. Add the fenced code box's matching bottom row.
- In `docs/design-system.md`, add an `inline_code` row to the token table, and say the `terminal_text` row's "no shade" now covers identifiers only. Note the reversal there too, and the code box bottom padding near the copy-button text (around line 935).
- Add `repos/aura-harness/changelog.d/<branch-suffix>.md` under "Changed", following the existing format.

## Checks

Run these from `repos/aura-harness`:
- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-widgets`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship`.

## What could go wrong

- Message prose 2px taller per line shifts everything below it. Tests that pin pixel heights of prose may need updating; the goldens are the main ones. The inbox chevron stays top-aligned in a 20px line, 1px above the text's centre, which is acceptable.
- Other terminal screens that render inline code (inbox headlines, notices, the plan doc) get the `surface` cell fill too. That is intended for inline code everywhere.
