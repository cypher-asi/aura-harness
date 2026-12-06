---
name: Queue output bottom runway like chat
overview: Give the merge entry panel's run output (and the merge runner panel, which shares the same source) a blank runway of rows that scroll with the content, the same size as the chat's (half the body, `RUNWAY_SHARE`). Following the output then lands with the gap under the last line, and scrolled up the text still runs down to the panel's edge.
created_at: 2026-12-05T20:16:34Z
author: dc64b5d5cefbdc53086204cb6f600b2113d063f094b996b9033685581c2dc816
model: claude/claude-opus-5-5
machine: aura-rus475-dc64
todos:
- id: start
  content: git_start_task for queue-output-bottom-gap-like-chat
  status: pending
- id: least-runway
  content: Add least_runway to app/runway.rs, use it in runway_rows, re-export from app/mod.rs
  status: pending
- id: run-source
  content: Add runway field and content_len to RunSource; blank runway rows in len/rows/rows_before/visible; Source::content_len
  status: pending
- id: merge-entry
  content: Set the runway in merge_entry.rs draw_shown; footer counts content lines only
  status: pending
- id: runner-panel
  content: record_source takes the runway for the runner panel; draw_record footer counts content lines
  status: pending
- id: tests
  content: Add gap/follow/full-bleed test in merge_entry_live.rs, runner gap test, fix the scroll-up test, least_runway unit test
  status: pending
- id: docs
  content: Update module docs, STYLEGUIDE Runway bullet, add changelog.d entry
  status: pending
- id: gates
  content: Run fmt check, clippy -D warnings, cargo test -p aura-ui-terminal, check_file_size.sh, desktop queue tests
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Queue output bottom runway like chat

Give the merge entry panel's run output (and the merge runner panel, which shares the same source) a blank runway of rows that scroll with the content, the same size as the chat's (half the body, `RUNWAY_SHARE`). Following the output then lands with the gap under the last line, and scrolled up the text still runs down to the panel's edge.

## Todos

- [ ] git_start_task for queue-output-bottom-gap-like-chat
- [ ] Add least_runway to app/runway.rs, use it in runway_rows, re-export from app/mod.rs
- [ ] Add runway field and content_len to RunSource; blank runway rows in len/rows/rows_before/visible; Source::content_len
- [ ] Set the runway in merge_entry.rs draw_shown; footer counts content lines only
- [ ] record_source takes the runway for the runner panel; draw_record footer counts content lines
- [ ] Add gap/follow/full-bleed test in merge_entry_live.rs, runner gap test, fix the scroll-up test, least_runway unit test
- [ ] Update module docs, STYLEGUIDE Runway bullet, add changelog.d entry
- [ ] Run fmt check, clippy -D warnings, cargo test -p aura-ui-terminal, check_file_size.sh, desktop queue tests
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The chat already does what COO2 asks. `aura-ui-terminal/src/app/runway.rs` adds a runway of blank rows after the conversation's end. The runway is part of the scrolled content, so the chat's total row count includes it. It is at least `height / RUNWAY_SHARE` rows (`RUNWAY_SHARE = 2` in `view/chat/mod.rs`). Following the end scrolls to the true end, runway included, and `↓ N lines below` counts only real text. The desktop's pixel chat (`aura-desktop/src/chat/paint.rs`) uses the same share.

The QUEUE output view is not the chat. It is the merge entry panel over the chat (`renderer/detail/merge_entry.rs`, opened by `open_merge_entry` from QUEUE's Live run). The desktop draws it through the grid, too. It builds a `Source::Run(RunSource { head, body })` (`renderer/detail/source/run.rs`) and scrolls it by source line. `last_page_start` puts the last output line on the body's last row, so following ends flush against the bottom border or the to-do drawer. The merge runner panel (`renderer/detail/mod.rs`, `record_source` and `draw_record`) builds the same `RunSource` and has the same problem.

## The change: a runway inside `RunSource`

The runway goes into the scrolled source as trailing blank lines, so the scroll and follow code does not change.

- In `app/runway.rs`, add `pub(crate) const fn least_runway(height: usize) -> usize { height / RUNWAY_SHARE }`. Use it inside `runway_rows`, then re-export it from `app/mod.rs` next to `ChatFit`. The chat and the run views then share one size rule.
- Give `RunSource` a `runway: usize` field (blank rows after the head and body). In `run.rs`, add `content_len()` (the head plus the body) and make `len()` return `content_len() + runway`. Each index at or past `content_len()` is one blank row in `rows`, a plain `Line::default()` in `visible`, and is counted one row each in `rows_before`. The body index passed to `RunBody::rows_before` and `RunBody::rows` is clamped to the body's length, so a partial line is never measured for a runway index.
- Add `Source::content_len()` in `source/mod.rs`: the run's content for `Run`, and `len()` for every other variant. `last_page_start`, `rows_before` and `visible` need no change, because the runway lines are ordinary one-row lines. The largest scroll therefore ends with the runway's last row at the bottom.
- In `merge_entry.rs`, set `runway: least_runway(rows.height)` where the run source is built in `draw_shown`. The source for an entry that left the queue keeps 0, because there is nothing to follow. The scrollbar's `ScrollView.total` stays `source.len()` (runway included, as the chat's does), so the thumb reaches the bottom at the true end. `footer` gets the content length instead: the counter reads `first+1 - min(first+shown, content) / content`, and `N more below` is `content - min(first+shown, content)`. That way it never counts the runway, matching the chat's rule.
- In `detail/mod.rs`, `record_source` takes the runway and gives the runner panel `least_runway(rows.height)`. `draw_record` uses the same content-based counter and below count. Records, processes and threads stay `Source::Styled` with no runway.

Follow-the-tail needs no new code. `runner_panel_drawn` sets the scroll to `max_scroll` while following, and `max_scroll` now includes the runway, so live output lands at the true bottom with the gap under it. `runner_panel_scrolled` still turns following back on at `scroll >= max_scroll`. Scrolled up, the body rows run to the border as before, because the gap is content and not a margin.

## Tests

- Add a test to `renderer/tests/merge_entry_live.rs`. With 200 lines, `scroll_detail_down(usize::MAX)` and a render at 140 by `TALL`, it reads `app.areas.chat_rows`, takes `least_runway(height)`, and asserts that `line 199` sits exactly that many rows above the body's last row, with only blank rows under it. It then sends more lines and asserts that the newest line sits the same gap above the bottom, which proves following lands at the true bottom. Last, it scrolls up by the runway plus a few lines and asserts that the body's last row holds output text (full bleed), with the footer counter's last equal to its total at the end.
- Update `test_the_panel_follows_output_at_its_bottom_and_stays_put_scrolled_up`. It scrolls up by `runway + 5` instead of 5, because 5 now stays inside the runway, where new lines fill the gap as in the chat. The `15 more below` assertion stays as it is.
- Add a short test to `renderer/tests/merge_runner.rs`: following, the runner panel's last output line sits the runway above the body's bottom.
- `runway.rs` tests get an assertion that `least_runway(20) == 10` and that `runway_rows` still agrees.

## Docs and gates

- Update the module docs of `merge_entry.rs`, `source/run.rs` and `app/runway.rs`, and the Runway bullet in `aura-ui-terminal/STYLEGUIDE.md`, to say that the merge entry and runner panels end on the same runway.
- Add `repos/aura-harness/changelog.d/queue-output-bottom-gap-like-chat-rus475.md`.
- Run the gates from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, and `bash scripts/check_file_size.sh`. Then run `cargo test -p aura-desktop queue` to check that the desktop's queue tests still pass. Then ship with `git_ship`.

## What could go wrong

Other renderer tests that assume the run views' bottom is flush may shift by the runway. The most likely are the runner panel's focus tests in `todo_drawer_merges.rs` and `system_members.rs`. Fix each one by measuring from the runway, not by removing the runway. A short entry whose content fits on screen can now scroll down by a few lines into the gap. The chat behaves the same way, so this is accepted.
