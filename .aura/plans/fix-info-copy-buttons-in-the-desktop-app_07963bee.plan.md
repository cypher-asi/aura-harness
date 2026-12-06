---
name: Fix INFO copy buttons in the desktop app
overview: In the desktop app, the copy buttons on INFO's CHANNEL and PROJECT headings get thrown away every frame. A click on one then lands on the heading and folds it. The fix keeps those buttons, so a click copies, shows the check and leaves the heading as it was. Tests cover this at both the terminal-UI level and the desktop level.
created_at: 2026-12-05T00:49:28Z
author: 54481e45c8993ea65b7674e91548de416ce32ab5028f191f88de079ea31722ec
model: claude/claude-opus-5-5
machine: aura-rus413-5448
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: spot-released
  content: Add `released` to CopySpot, plus release_copy_buttons and the blank-aware check in drop_covered_copy_buttons
  status: pending
- id: hook-release
  content: 'Call release_copy_buttons from release_hosted before blank_rows; set released: false in both callers'
  status: pending
- id: tui-tests
  content: 'Add hosted-mode tests: INFO copy, label still folds, check and revert, covered drop, merge OUTPUT copy, and a unit test'
  status: pending
- id: desktop-test
  content: Add an end-to-end desktop test pointer/tests/info_copy.rs for the clipboard effect, no fold, check and revert
  status: pending
- id: docs-changelog
  content: Update the copy_buttons.rs module invariants and add the changelog.d fragment
  status: pending
- id: verify
  content: Run fmt, clippy, focused tests and the file-size check
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship and report the cause
  status: pending
---

# Fix INFO copy buttons in the desktop app

In the desktop app, the copy buttons on INFO's CHANNEL and PROJECT headings get thrown away every frame. A click on one then lands on the heading and folds it. The fix keeps those buttons, so a click copies, shows the check and leaves the heading as it was. Tests cover this at both the terminal-UI level and the desktop level.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Add `released` to CopySpot, plus release_copy_buttons and the blank-aware check in drop_covered_copy_buttons
- [ ] Call release_copy_buttons from release_hosted before blank_rows; set released: false in both callers
- [ ] Add hosted-mode tests: INFO copy, label still folds, check and revert, covered drop, merge OUTPUT copy, and a unit test
- [ ] Add an end-to-end desktop test pointer/tests/info_copy.rs for the clipboard effect, no fold, check and revert
- [ ] Update the copy_buttons.rs module invariants and add the changelog.d fragment
- [ ] Run fmt, clippy, focused tests and the file-size check
- [ ] Ship through the merge queue with git_ship and report the cause

<!-- end of generated header: edit below -->

## What goes wrong

The terminal UI keeps a list of the copy buttons it drew each frame (`CopySpot` in `crates/ui/aura-ui-terminal/src/app/copy_buttons.rs`). A press on one is taken in `press_panel` (`app/mouse.rs`) before the heading under it, so it copies and the heading does not fold. That works in a terminal, and the existing tests in `renderer/tests/copy_buttons.rs` pass.

The desktop app works differently. It paints the side panels' lists itself (`set_host_panels(true)`). After the panels draw, `capture_list_bands` → `release_hosted` (`app/list_bands.rs`) blanks those rows in the grid buffer: each cell is reset and marked `skip`, and the window paints them from the pane view. Later in the same frame, `drop_covered` (`renderer/mod.rs`) calls `drop_covered_copy_buttons`. That function drops any copy button whose cells no longer read what it drew, to catch a menu drawn over it. On a hosted panel the cells are now blank, so it drops INFO's buttons every frame. The click finds no copy button, falls through to `click_channel_info` and folds or opens the section. Nothing reaches the clipboard, and the button never lights or shows its check.

**Root cause in plain words:** in the desktop app the side panel is painted by the window, and the grid underneath is left blank. The check meant to spot a button hidden under a menu saw those blank cells, decided the button was covered and forgot it. So the click went to the heading behind it.

The other copy buttons work and are only regression-tested here. The OUTPUT heading's `⧉ Copy` on a merge (`CopyKey::RunOutput`) sits over the chat. That area is drawn in the grid and is never released. The LOG tab's button and the code blocks' buttons have their own paths and already pass desktop tests (`pointer/tests/menus.rs`, `native_copy.rs`).

## The fix

A copy button inside a hosted panel's rows is marked as released when those rows are blanked. From then on it counts as covered only if something is drawn over the blank.

- Add `released: bool` to `CopySpot`. Set it to `false` in the two places that build one: `renderer/channel_info.rs` `record_copy_buttons` and `renderer/detail/output_copy.rs` `record_button`.
- Add `App::release_copy_buttons(&mut self, rows: Rect, buffer: &Buffer)` in `app/copy_buttons.rs`. For each spot whose area lies wholly inside `rows` (`rows.intersection(spot.area) == spot.area`) and still reads `spot.drawn` in `buffer`, it sets `released = true`.
- Call it in `release_hosted` (`app/list_bands.rs`) for each hosted view's `rows`, before `blank_rows`.
- In `drop_covered_copy_buttons`, keep a released spot only while every one of its cells still equals a blanked cell: `Cell::default()` reset with `set_skip(true)`. This is a full cell compare, the same as `ListBand::cover`. Spots that were not released keep today's symbol compare.
- Update the module doc's invariants in `app/copy_buttons.rs` to say a hosted panel's buttons survive the blanking, and that a menu or notice drawn over them still drops them.

Look and timing stay as they are. The `CopyButton` already switches to `✓` in `theme.colors.success` for `design::COPIED_FLASH`, as every other copy button does. The desktop paints the hosted heading from its `PaneView`, which carries the button's copied state. No colours or sizes change.

## Tests

The new terminal-UI tests go in `crates/ui/aura-ui-terminal/src/renderer/tests/copy_buttons.rs`, using `info_with_project`, with `set_host_panels(true)` and `set_host_icons(true)` before rendering. Each one fails without the fix.

- Clicking the CHANNEL button copies `#zode`, and the section stays open. Clicking the PROJECT button copies `/src/zodeproj`.
- Clicking the heading's label still folds it, and nothing is copied.
- The check shows at once and reverts. Read the button cells from the hosted view: draw `app.pane_views()` with `PaneView::draw` and read the button's columns. They show the check, then the copy glyph again after `age_copied(COPIED_FLASH)` and `tick()`.
- A notice or menu drawn over a released button still drops it (`set_string` over its area, then `drop_covered_copy_buttons`).
- The merge OUTPUT `Copy` button still copies the run as it came with host panels and host chat on. Add this as a hosted variant of `test_the_output_headings_copy_button_copies_the_run_as_it_came` in `renderer/tests/merge_entry_panel.rs`.

A unit test in `app/copy_buttons.rs` covers the keep/drop decision for a released spot: blank cells keep it, and a written cell drops it.

An end-to-end desktop test goes in a new `crates/surface/aura-desktop/src/shell/pointer/tests/info_copy.rs`, registered in `tests/mod.rs`. It follows `side_folds.rs` `channel_stage`, with a channel whose project has a folder:

- Find the copy glyph (`Icon::Copy.glyph(tui.host_icons())`) on the CHANNEL heading row with `shown_row`.
- Click it with `click_glyph`, then draw.
- Assert that `take_effects()` is `[Effect::Copy("#zode")]`, the `#zode` detail line still shows, and the row now shows `Icon::Checkmark`'s glyph. After `age_copied` + `tick` + draw, the copy glyph is back.
- Clicking the CHANNEL label folds the section and copies nothing.

## Shipping

- Call `git_start_task` with "copy button in info panel".
- Write the changelog fragment `repos/aura-harness/changelog.d/<branch-suffix>.md` under `##### Fixed`. It says that in the desktop app, INFO's copy buttons now copy instead of folding their heading, and show the check.
- Run these checks from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal copy_button`, `cargo test -p aura-ui-terminal merge_entry_panel`, `cargo test -p aura-desktop info_copy`, `cargo test -p aura-desktop side_folds` and `bash scripts/check_file_size.sh`.
- Ship with `git_ship`.

The change stays within the copy buttons and how their clicks are routed. It does not touch drag selection (RUS408) or scrollbar code (RUS412).
