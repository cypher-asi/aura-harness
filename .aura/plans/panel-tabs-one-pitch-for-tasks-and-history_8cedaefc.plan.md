---
name: 'Panel tabs: one pitch for TASKS and HISTORY'
overview: Switching a channel panel from TASKS to HISTORY moves the "Today" heading because the desktop paints the two tabs' rows at different heights. Lay TASKS out at the same two-row pitch as MEMBERS and HISTORY, draw its day headings through the shared `day_heading`, and lock the shared layout with a test.
created_at: 2026-12-04T06:40:13Z
author: e12981f33dca30afca2548e5d84212c89847829643d37c548cc58a42679ec555
model: claude/claude-opus-5-5
machine: aura-rus342-e129
todos:
- id: tasks-pitch
  content: Lay TASKS out with Body::items at the two-row pitch (ITEM_ROWS = 2) in renderer/tasks/mod.rs
  status: pending
- id: shared-heading
  content: Draw TASKS day rows with the shared day_heading and drop unused imports
  status: pending
- id: docs
  content: Update docs of tasks/mod.rs, Body::items, day_heading.rs and list_padding.rs
  status: pending
- id: test
  content: 'Add list_padding test: TASKS, HISTORY and MEMBERS share one band pitch and Today row'
  status: pending
- id: verify
  content: Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; fix fallout
  status: pending
- id: ship
  content: Write changelog fragment and git_ship; report to COO2
  status: pending
---

# Panel tabs: one pitch for TASKS and HISTORY

Switching a channel panel from TASKS to HISTORY moves the "Today" heading because the desktop paints the two tabs' rows at different heights. Lay TASKS out at the same two-row pitch as MEMBERS and HISTORY, draw its day headings through the shared `day_heading`, and lock the shared layout with a test.

## Todos

- [ ] Lay TASKS out with Body::items at the two-row pitch (ITEM_ROWS = 2) in renderer/tasks/mod.rs
- [ ] Draw TASKS day rows with the shared day_heading and drop unused imports
- [ ] Update docs of tasks/mod.rs, Body::items, day_heading.rs and list_padding.rs
- [ ] Add list_padding test: TASKS, HISTORY and MEMBERS share one band pitch and Today row
- [ ] Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; fix fallout
- [ ] Write changelog fragment and git_ship; report to COO2

<!-- end of generated header: edit below -->

## Why the heading moves

The desktop app paints the terminal UI's side-panel lists itself. Each list asks `Body` for its rows area. `Body::list` gives a single-line list, and `Body::items(app, (area, inner), n)` gives a list whose items are `n` rows tall. At the desktop's pitch (`ListPitch { cell: 18, gap: 9 }`), every item gets one gap, shared among its rows. The list is recorded as a `ListBand` with one row height for the whole band, and `aura-desktop/src/paint/bands/pitch.rs` centres each row's text in that height, stretched to fill the panel.

The tabs of an open channel's side panel are MEMBERS, INFO, QUEUE, TASKS and HISTORY (`app/processes/side_tab.rs`). They are laid out differently:

- HISTORY (`renderer/channel_history.rs`) and MEMBERS (`renderer/channel_side.rs`) use `Body::items(.., 2)`. Each row is 23 px.
- TASKS (`renderer/tasks/mod.rs`) uses `Body::list`. Every row, the day heading included, is 27 px, so a task's title plus detail takes 54 px where a HISTORY item takes 46.
- TASKS also builds its own `ListHeading::foldable(day_name(..), open).with_hover(..)` instead of the shared `renderer/day_heading.rs::day_heading` that HISTORY, QUEUE, MEMBERS' archive and ARCHIVE use. Today the two produce the same heading, but they can drift apart.

Both tabs start their list at the same grid row, right under the tab bar. The difference is the row height. "Today" is centred in a taller row on TASKS, so it sits lower there and jumps up on HISTORY, and every row under it is spaced differently.

## The fix

A TASKS item has the same shape as a HISTORY or MEMBERS item: a title, then a muted detail row (who does it and how it stands). It is a two-row list, as `view/item.rs` describes those, but it was laid out as a single-line list.

- In `renderer/tasks/mod.rs`, add a private `ITEM_ROWS: usize = 2` constant. Its doc should say that TASKS shares the side panel with MEMBERS and HISTORY and uses their pitch, so switching tabs leaves the headings and rows in place. Replace `Body::list(app, area, inner)` with `Body::items(app, (area, inner), ITEM_ROWS)`. Scrolling, hit areas and `set_task_rows_area` keep working, because they read `body.rows()` and `body.visible()`, which only shrink to whole items at the desktop pitch. A terminal is unchanged, because the default pitch returns the area as it is.
- In the same file, draw `TaskRow::Day` with `day_heading(day, open, hovered)` from `super::day_heading`. Drop the now-unused `day_name`, `ListHeading` and `chrono::Local` imports if nothing else uses them. Update the module doc to say the day headings are the shared ones.
- Update the doc comments of `Body::items` (`renderer/chrome.rs`) and `renderer/day_heading.rs` to name TASKS among the lists that use them. `Body::items` should also note that `item_rows` is the pitch an item counts as, since a task can wrap past two rows.

**Decision:** TASKS outside a channel (in the agent side panel next to SANDBOX, REPO, PROCESSES and TRACE) gets the two-row pitch too. Its rows then match MEMORY and BENCH, the other two-row lists, so the tab follows one rule wherever it appears. The single-line lists keep their 27 px rows.

**Decision:** QUEUE stays as it is. Its entries are four rows tall, and a document header sits above its list ("MERGES INTO …"), which RUS341 is changing right now. A band has one row height, so QUEUE could only match by giving each entry two gaps, which breaks the one-gap-per-item rule. I'll record this in the report as the one remaining difference. INFO is a document with no list, so it has nothing to align.

None of this touches the queue header (RUS341), runner border (RUS340), "+N more" toggle (RUS337), list item and header heights or fonts in the design system (RUS333), icon buttons (RUS330) or theme tabs (RUS334). The change is limited to `tasks/mod.rs` plus doc comments and tests.

## Tests

Add a test to `renderer/tests/list_padding.rs`, which already checks MEMBERS and HISTORY bands at the `DESKTOP` pitch. Its name should state the rule, for example `a_channels_tasks_members_and_history_share_one_pitch_so_the_day_heading_stays_put`. Use `channel_tasks_app()` from `channel_tasks.rs` (make it reachable if needed), or `padded_app()` with the channel opened. Give it a plan or task changed today and a user post sent today, so both tabs open with a "Today" heading. Rendered headings may be upper case; check with `render_rows_sized` and match what is drawn. Then:

- On TASKS, record the grid row of the "Today" heading and the band over it: its `rows`, `shown` and `tall`.
- Switch to HISTORY and assert the heading's row and the band are identical.
- Assert MEMBERS' band has the same `tall` (`TWO_LINES`).

Without the fix this test fails (`tall` is 27 vs 23, and `shown` differs). Also update the `list_padding.rs` module doc to mention TASKS.

Then run the existing tests that cover TASKS: `renderer/tests/channel_tasks.rs`, `renderer/tasks/tests.rs`, `app/tests/wheel_every_list`, `app/tests/channel_tasks.rs`, the desktop's `shell/snapshot/panel_rest.rs` (TASKS painted from its view), and `paint/bands` tests. Fix any that assumed TASKS' rows were 27 px. Those would be assertions about the layout, not behaviour, so update them to the shared pitch.

## Checks and shipping

Run these from `repos/aura-harness`:
- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Add `repos/aura-harness/changelog.d/panel-tabs-consistent-layout-no-header-j-rus342.md` under `### Panel tabs keep their headings in place`, with a `##### Fixed` note: switching the channel panel between TASKS and HISTORY no longer moves the day heading, and TASKS' rows now have the same height as MEMBERS' and HISTORY's.

This is already the task's branch (`aura/panel-tabs-consistent-layout-no-header-j-rus342`, off the latest main). Ship it with `git_ship`. If the queue flags a conflict with RUS333's height work, pull main, resolve it on this branch and ship again. The report to COO2 should say what was unified (the TASKS pitch and the shared day heading), that QUEUE is the remaining exception and why, and anything odd seen in the merge queue.
