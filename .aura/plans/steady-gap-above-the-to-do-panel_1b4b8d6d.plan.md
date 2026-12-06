---
name: Steady gap above the to-do panel
overview: Make the list docked right under the chat (to-do drawer, queue, plan bar or bench panel) always start under the chat's bottom line, as it does today only while `↓ N lines below` shows, so the label coming or going never moves the panel or its rows. Desktop-only visual change, flagged from the terminal app; tests in both.
created_at: 2026-12-06T00:33:29Z
author: ccdf0b65f66bc280b6a67918445940e2bd2f74658982d6ac2e1162dda55a49bd
model: claude/claude-opus-5-5
machine: aura-rus514-ccdf
todos:
- id: flag
  content: Add `ListBand::clears_top` and `App::clear_chat_line`, called from `render_input_stack`
  status: pending
- id: paint
  content: Skip the rise in `pitch.rs` `inset` for a band that clears its top; update docs
  status: pending
- id: desktop-tests
  content: 'Desktop tests: label on/off leaves the docked band''s rows unchanged; strokes unit test'
  status: pending
- id: terminal-tests
  content: 'Terminal tests: docked rows unchanged by the label; flag set only under the chat'
  status: pending
- id: docs-changelog
  content: Update STYLEGUIDE paragraph and write the changelog.d entry
  status: pending
- id: checks-ship
  content: Run fmt, clippy, tests and file-size check, then git_ship
  status: pending
---

# Steady gap above the to-do panel

Make the list docked right under the chat (to-do drawer, queue, plan bar or bench panel) always start under the chat's bottom line, as it does today only while `↓ N lines below` shows, so the label coming or going never moves the panel or its rows. Desktop-only visual change, flagged from the terminal app; tests in both.

## Todos

- [ ] Add `ListBand::clears_top` and `App::clear_chat_line`, called from `render_input_stack`
- [ ] Skip the rise in `pitch.rs` `inset` for a band that clears its top; update docs
- [ ] Desktop tests: label on/off leaves the docked band's rows unchanged; strokes unit test
- [ ] Terminal tests: docked rows unchanged by the label; flag set only under the chat
- [ ] Update STYLEGUIDE paragraph and write the changelog.d entry
- [ ] Run fmt, clippy, tests and file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop paints each list as a `ListBand` (recorded by `aura-ui-terminal`, painted by `aura-desktop`). In `crates/surface/aura-desktop/src/paint/bands/pitch.rs`, `inset` lets a band rise half a grid row into a bare horizontal border above it, so its first row starts on the stroke. When that border row holds text across the band, as the chat's bottom line does while it shows `↓ N lines below`, `is_rule` is false and the rise is zero: the band starts under the row. So with the label the to-do drawer's header sits half a row lower, and its rows are rescaled to a span half a row shorter; without it they jump back up. That is the shift the user sees.

The terminal has no shift: the label is drawn on the chat panel's bottom border row and every docked list starts on the row under it either way (pinned by `renderer/tests/lines_below_clear.rs`).

## The change

The user wants the gap that the label produces, always. So the band right under the chat's line never rises into it, label or not. Lists stacked under another list (the queue under the drawer) keep reaching into the border they share, as `fold_motion::the_todo_drawer_folds_smoothly_over_the_queue` expects, and side panels are untouched.

- **New flag on `ListBand`** in `crates/ui/aura-ui-terminal/src/app/list_bands.rs`: `pub clears_top: bool`, false in `ListBand::new`, documented in three lines as "the band starts under the border row above it, never on its stroke, as under a row holding text: the list right under the chat's line". The file is at 491 lines, so keep the addition to about five lines (limit 500).
- **Set it for the band under the chat** with a new `App::clear_chat_line(&mut self, chat: Rect)` in `app/list_bands/dock.rs`: every band whose `rows.start == chat.bottom()` and whose columns overlap the chat's gets `clears_top = true`. Mention it in that module's doc. Call it at the end of `render_input_stack` in `renderer/mod.rs`, after `queue_panel::render`, passing `chat_column[0]` (the chat panel), so it covers whichever docked list comes first (plan bar, drawer, bench or queue) and never reads a stale `areas.chat` from another screen.
- **Honour it in the painter**: in `pitch.rs` `inset`, the rise is half a row only when `!band.clears_top` as well as the existing conditions. Everything else (row tops, pinned row, `holds`, `cell_in_bands`, folds, pointer mapping) goes through `RowPitch`, so it follows.
- **Docs**: update the module docs of `pitch.rs` and `chat/rims.rs` (the docked list now always starts under the chat's line, not only under a labelled row), the paragraph in `crates/ui/aura-ui-terminal/STYLEGUIDE.md` around line 1338 ("starts it under that row while the label shows" becomes "whether or not the label shows"), and the module doc of `shell/pointer/tests/lines_below_clear.rs`.

The chat's own bottom edge (`Rims`) does not change: it stops on the stroke at the body's first column either way, so the conversation does not move either.

## Tests

Desktop (`aura-desktop`):
- In `shell/pointer/tests/lines_below_clear.rs`, replace `at_the_chats_end_the_drawer_still_runs_up_to_the_line` (it asserts the old behaviour) with a table test over the drawer open, the drawer folded and the queue: at the chat's end (no label) record the docked band's `rows` and `band_row_span` for every row `0..=shown`; scroll up until the label shows and record again; assert they are equal and that the first row's top is `0.0` (under the line's row) in both. Factor the queue setup of `the_queue_under_the_chat_keeps_clear_of_the_label` into a helper both use. Keep the existing `assert_clear` tests.
- In `paint/bands/tests/strokes.rs`, add a unit test: `boxed(3)` with `clears_top = true` starts its first row at 18 (under the top stroke's row, as `labelled` does) and still reaches the bare bottom stroke at 80.

Terminal (`aura-ui-terminal`), in `renderer/tests/lines_below_clear.rs`:
- For each `Docked` case and every height in `HEIGHTS`, render at the chat's end and scrolled up; every row under the chat's line is the same in both renders (the label moves no docked row).
- At a desktop pitch (`ListPitch { cell: 18, gap: 9 }`) with the drawer and the queue both docked, the band starting at `chat.bottom()` has `clears_top` with and without the label, and the queue's band under the drawer does not.

RUS507's live-rows tests and RUS505's `chat_floor` and `small_window` tests must keep passing; this change does not touch their code.

## Shipping

- Start with `git_start_task` ("steady gap above the to-do panel") and write `repos/aura-harness/changelog.d/<last part of the new branch>.md`: a Fixed entry saying the to-do drawer and the other lists docked under the chat keep the same gap under the chat whether or not `↓ N lines below` shows, so the label no longer moves them.
- From `repos/aura-harness`: `cargo fmt --all`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. Then `git_ship`.

## What could go wrong

- A desktop test with hard-coded pixel positions of the drawer at the chat's end may now be half a row off; fix such a test to the new position only where it measured the drawer under the chat, and say so in the report.
- If `chat_column[0].bottom()` ever differs from the docked list's first row (a review bar in between, which records no band), no band is flagged and that list behaves as before; acceptable, since the label is then not on its border.
