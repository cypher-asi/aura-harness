---
name: Fix aura-desktop's 18 failing lib tests after the hosted-panel change
overview: 'Commit a201d87c blanks a hosted side panel''s grid cells (and the list bands'' copies) once the frame is captured, so the desktop paints and copies from the panel''s view. Seventeen tests still read those blanked cells and are stale. One failure is a real regression: the fold chevron''s turn animation looks for arrows in the blanked grid and no longer fires in the side panels.'
created_at: 2026-12-01T23:28:09Z
author: 0cd036a5b093651749e380f7e7fd8fe3af5229ef9ee5482918ea9f2d56445934
model: claude/claude-opus-5-5
machine: aura-rus215-0cd0
todos:
- id: branch
  content: git_start_task for the fix
  status: pending
- id: shown-row
  content: Add paint::panels::shown_row and Shell::shown_row; refresh panels.rs module doc
  status: pending
- id: turn-bug
  content: turn.rs row_cells reads shown_row so fold chevrons turn in hosted panels
  status: pending
- id: text-helpers
  content: Shell::text and router testing::screen build lines from shown_row
  status: pending
- id: test-fixes
  content: Update lists.rs agent_on/chevron test and plan_badge.rs to read shown rows
  status: pending
- id: verify
  content: Run aura-desktop and aura-ui-terminal lib tests; fix any real routing bug left
  status: pending
- id: lint
  content: cargo fmt, clippy -D warnings, check_file_size.sh
  status: pending
- id: ship
  content: Changelog entry, git_ship, report stale vs real per test
  status: pending
---

# Fix aura-desktop's 18 failing lib tests after the hosted-panel change

Commit a201d87c blanks a hosted side panel's grid cells (and the list bands' copies) once the frame is captured, so the desktop paints and copies from the panel's view. Seventeen tests still read those blanked cells and are stale. One failure is a real regression: the fold chevron's turn animation looks for arrows in the blanked grid and no longer fires in the side panels.

## Todos

- [ ] git_start_task for the fix
- [ ] Add paint::panels::shown_row and Shell::shown_row; refresh panels.rs module doc
- [ ] turn.rs row_cells reads shown_row so fold chevrons turn in hosted panels
- [ ] Shell::text and router testing::screen build lines from shown_row
- [ ] Update lists.rs agent_on/chevron test and plan_badge.rs to read shown rows
- [ ] Run aura-desktop and aura-ui-terminal lib tests; fix any real routing bug left
- [ ] cargo fmt, clippy -D warnings, check_file_size.sh
- [ ] Changelog entry, git_ship, report stale vs real per test

<!-- end of generated header: edit below -->

## What the commit changed

`a201d87c` made `capture_list_bands` call `release_hosted` in `aura-ui-terminal/src/app/list_bands.rs`. Once the frame is captured, that call resets every cell in a hosted pane view's rows and marks it `skip`, in the frame buffer and in each `ListBand`'s copy. The desktop paints those rows from `Shell::lists` (`PanelList`, drawn from the views), and a copy reads `overlay_views`. A menu or notice drawn later uses ratatui's `Clear`, which resets cells to `Cell::EMPTY`, so cells drawn over a panel are not marked `skip`. The commit already updated one test helper for this (`find_text` in `shell/snapshot/panel_docs.rs`). The other helpers still read the grid. I confirmed this in the code but have not changed or rerun any test yet. Every failing panic is a "no X on screen" or "contains" assertion against blank panel rows.

## One shared way to read what the window shows

Add a free function `shown_row(lists: &[PanelList], y: u16, cells: &[Cell]) -> Cow<[Cell]>` to `aura-desktop/src/paint/panels.rs`. It returns grid row `y`, but where a cell inside a list's columns is `skip` (left blank for a hosted panel), it uses the cell the list drew. Cells something was drawn over keep the grid's, so menus stay readable. Update that module's doc comment, which still says the grid holds the panels for the pointer and selection. Give `Shell` a `shown_row(&self, y)` wrapper over `self.cells` and `self.lists` (in `shell/mod.rs`, well under 500 lines).

## The real bug: fold chevrons no longer turn in side panels

`shell/pointer/turn.rs` reads `row_cells(row)` from `self.cells`. It reads them in `watch_folds`, when the press happens, and in `flipped`, after the next render, to spot the `▸`/`▾` the click flipped. Hosted rows are now blank there, so the agents list's chevron switches at once instead of turning. Writing the turning glyph into `self.lists` still works. Fix: make `row_cells` return `self.shown_row(row)` (a `Cow`). This keeps what the commit set out to do, since the view stays what is painted. Test: `lists::a_click_that_folds_an_agent_turns_its_chevron_over_the_next_frames`, which will read the chevron cell through `shown_row` instead of `shell.cells[at]`.

## Stale tests: update the helpers, not the behaviour

- In `Shell::text()` (cfg(test)), build each line from `shown_row`. This fixes the five screens tests (`an_empty_archive…`, `cloud_agents…`, `policies_read…`, `the_kernel_bar…`, `the_repo_tab…`), two tabs tests (`tabs_are_workspaces…`, `a_closed_tab…`), `chat::the_close_box…` and `chat::the_cross_sits…` (through `record_over_the_chat`), and `menus::right_clicking_a_project_opens_its_menu`.
- In `router/testing.rs`, after drawing, `screen` builds `paint::panels::lists(tui.pane_views(), 120, &theme)` and makes each line from `shown_row`. This fixes the three `router::tests::moves` tests and `tabs::a_tab_dragged_while_a_move_closes_another_stays_the_one_dragged`, all of which go through `pick_move`/`cell_of`.
- In `shell/pointer/tests/lists.rs`, `agent_on` reads the band's own copy, which the commit blanks on purpose. Read `shell.shown_row(y)` inside the band's columns instead. This fixes `a_click_low_on_a_taller_list_row_opens_the_agent_drawn_there`.
- In `shell/snapshot/plan_badge.rs`, `badge_in_names_run` will scan `shown_row` rows instead of `shell.cells`. This fixes both plan_badge tests. If the content-face runs for hosted rows turn out to come only from the `PanelList`, check those runs instead, since they are what paints the name.

## Rule for anything that still fails

After the text fixes, a test that still fails at a click, menu or move (not at reading text) means pointer routing really broke. That would go through `panel_press_at` or `panel_menu` in `aura-ui-terminal/src/app/panel_input.rs`. In that case, fix the routing in the code and keep the hit-testing on the view. Do not loosen the test. The final report lists each test as stale or as a bug.

## Checks and shipping

- Run `cargo test -p aura-desktop --lib` and `cargo test -p aura-ui-terminal --lib` from `repos/aura-harness`.
- Run `cargo fmt`, `cargo clippy -p aura-desktop --all-targets -- -D warnings` and `bash scripts/check_file_size.sh`.
- Add the changelog entry `repos/aura-harness/changelog.d/<branch-suffix>.md`.
- Leave `.aura/queue-check.sh`, `start_work.rs` and `fs_tools/cmd/wait.rs` alone.
- Ship through `git_ship`.
