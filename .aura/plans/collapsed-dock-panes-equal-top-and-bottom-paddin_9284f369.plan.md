---
name: 'Collapsed dock panes: equal top and bottom padding'
overview: Make a folded TO-DO drawer or QUEUE panel docked under the chat paint its header row midway between the chat's bottom stroke and its own bottom stroke. The expanded state stays exactly as it is.
created_at: 2026-12-06T02:49:31Z
author: 2d5912e16ece7a25f21d77bae110bd011043fe47a373d735b635142296416f06
model: claude/claude-opus-5-5
machine: aura-rus555-2d59
todos:
- id: branch
  content: git_start_task for the fix
  status: pending
- id: flag
  content: Add ListBand::clears_foot and set it in clear_chat_line for a header-only band
  status: pending
- id: paint
  content: Skip the bottom drop in pitch.rs inset when clears_foot is set
  status: pending
- id: tests
  content: Add desktop strokes unit test, desktop folded-padding layout test, terminal pitch tests for drawer and queue
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, both crates' tests, file-size check
  status: pending
- id: ship
  content: Write changelog.d entry and git_ship
  status: pending
---

# Collapsed dock panes: equal top and bottom padding

Make a folded TO-DO drawer or QUEUE panel docked under the chat paint its header row midway between the chat's bottom stroke and its own bottom stroke. The expanded state stays exactly as it is.

## Todos

- [ ] git_start_task for the fix
- [ ] Add ListBand::clears_foot and set it in clear_chat_line for a header-only band
- [ ] Skip the bottom drop in pitch.rs inset when clears_foot is set
- [ ] Add desktop strokes unit test, desktop folded-padding layout test, terminal pitch tests for drawer and queue
- [ ] Run fmt, clippy -D warnings, both crates' tests, file-size check
- [ ] Write changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## Why the folded header sits low

At the desktop pitch (18 px cells), a folded drawer is two grid rows: the header row and its bottom border. Its top border is the chat's bottom line. `App::dock_band` records the header row as a one-row band led by a 27 px heading. `App::clear_chat_line` then sets `clears_top` on the list right under the chat, so the band starts at the bottom edge of the chat's line row instead of on its stroke. That keeps it clear of the `↓ N lines below` label.

The band's foot is not cleared. `inset` in `crates/surface/aura-desktop/src/paint/bands/pitch.rs` sees a bare rule under the band and adds half a cell (`drop`), so the header row is painted from the top of its grid row down to the bottom stroke, 27 px. The text is centred in that row, so there is 9 px + (27 − h)/2 above it and only (27 − h)/2 below it. That is the 9 px gap the user sees. The QUEUE panel folds through the same code (`queue_panel::dock`, then `dock_band`, then `clear_chat_line`), so it has the same bug when it is the first list under the chat. A folded pane that is not first under the chat already reaches both strokes, so it is symmetric and stays as it is.

## The fix

The fix adds one explicit flag on the band, `ListBand::clears_foot`, next to `clears_top`. When it is set, the band stops at the edge of the border row under it instead of on its stroke.

- In `crates/ui/aura-ui-terminal/src/app/list_bands.rs`, add `pub clears_foot: bool` with a short doc and set it to `false` in `ListBand::new`. The file has 488 lines, so keep the doc to a few lines to stay under 500.
- In `crates/ui/aura-ui-terminal/src/app/list_bands/dock.rs`, `clear_chat_line` also sets `clears_foot` on a band under the chat that is its header alone: one grid row, `shown == 1`, `heads == [0]`, not pinned. A small private helper decides this. This covers the folded TO-DO drawer, the folded QUEUE panel and any later dock list without changing the drawers' render code. Update the module doc.
- In `crates/surface/aura-desktop/src/paint/bands/pitch.rs`, `inset` adds `drop` only when `!band.clears_foot`. Update the module and `inset` docs. Painting, hover fill, hit-testing (`cell_in_bands` and `holds`) and the fold morph all go through `RowPitch`, so they follow automatically.

The folded band then spans one 18 px grid row. `fitting_lead` finds no rows under the lead, so the 27 px heading scales to 18 px. The header sits 9 px under the chat's stroke and 9 px over its own, with text and icons centred between them. The pane's height on screen does not change. Open, maximized and expanded drawers have more than a header, so `clears_foot` stays false and nothing changes for them. The fold motion moves rows by their middles (`paint/fold/morph.rs`), so the header's change in height does not make it jump when the click lands.

## Tests

- **Desktop paint unit test.** In `crates/surface/aura-desktop/src/paint/bands/tests/strokes.rs`, build a three-row box with a one-row lead band that clears its top and foot. Assert that its row spans 18 to 36 px with the strokes at 9 and 45, so the gaps are equal. Assert that without `clears_foot` it still reaches the bottom stroke.
- **Desktop layout test.** This is the test that pins the requirement. Add it in `crates/surface/aura-desktop/src/shell/pointer/tests/lines_below_clear.rs` (188 lines), reusing `with_notes`, `with_queue`, `header_button`, `click_at` and `crate::paint::band_row_span`. Fold the TO-DO drawer, and separately the QUEUE panel, under the chat. Assert that the header row's gap to the chat's stroke (top + half a cell) equals its gap to its own bottom stroke (rows × cell + half − bottom), to within half a pixel. For the open drawer, assert that its header still starts at 0 and that its band does not clear its foot.
- **Terminal-side test.** In `crates/ui/aura-ui-terminal/src/renderer/todo_drawer/tests/pitch.rs`, the folded drawer's band clears its top and foot, and the open one clears only its top. Add the same check for a collapsed queue in `renderer/queue_panel/tests/pitch.rs`.

Terminal goldens do not change, because a terminal records no bands.

## Merging with RUS543

RUS543's branch `aura/channel-chat-todo-insets-rus543` changes `renderer/chat_panel/mod.rs`, `chat_panel/text_area.rs`, a new `renderer/tests/channel_chat_insets.rs` and terminal goldens. None of those files are touched here, and terminal output does not change, so the two branches merge cleanly.

## Checks and shipping

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Start with `git_start_task` ("collapsed-pane-equal-padding"). Add `repos/aura-harness/changelog.d/<branch suffix>.md`, then `git_ship`.
