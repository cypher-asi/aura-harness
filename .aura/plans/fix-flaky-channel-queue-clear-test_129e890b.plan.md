---
name: Fix flaky channel_queue_clear test
overview: 'The clear-history test fails when the notice band, which rises on the real clock, has already covered QUEUE''s docked `Merges into main` row by the time the test draws its second frame. The fix is in the test: it checks the notices, then dismisses the last one before clicking again. It also replays the slow-machine timing on every run, so that path is always tested.'
created_at: 2026-12-05T06:09:20Z
author: b0caeac47a20f837b4334351a68c79629ccaaf035f2ab221e42d4cf092b4b3f8
model: claude/claude-opus-5-5
machine: aura-rus457-b0ca
todos:
- id: repro
  content: Add only the rewind to the test and capture the deterministic "Merges into" failure
  status: pending
- id: fix
  content: Assert both notices, rewind 50 ms, clear_notification before the second click
  status: pending
- id: verify
  content: Run the test, then 25 rounds of 3 parallel full-crate runs; record counts
  status: pending
- id: checks
  content: cargo fmt check, clippy -D warnings, scripts/check_file_size.sh
  status: pending
- id: changelog
  content: Write changelog.d/flaky-channel-queue-clear-test-rus457.md
  status: pending
- id: ship
  content: git_ship the branch and report to COO2
  status: pending
---

# Fix flaky channel_queue_clear test

The clear-history test fails when the notice band, which rises on the real clock, has already covered QUEUE's docked `Merges into main` row by the time the test draws its second frame. The fix is in the test: it checks the notices, then dismisses the last one before clicking again. It also replays the slow-machine timing on every run, so that path is always tested.

## Todos

- [ ] Add only the rewind to the test and capture the deterministic "Merges into" failure
- [ ] Assert both notices, rewind 50 ms, clear_notification before the second click
- [ ] Run the test, then 25 rounds of 3 parallel full-crate runs; record counts
- [ ] cargo fmt check, clippy -D warnings, scripts/check_file_size.sh
- [ ] Write changelog.d/flaky-channel-queue-clear-test-rus457.md
- [ ] git_ship the branch and report to COO2

<!-- end of generated header: edit below -->

## What fails and why

I reproduced it. I ran 25 rounds of three full-crate test binaries side by side (`aura_ui_terminal-*`, 75 runs). One run failed with `"Merges into" not in:` at `renderer/tests/support.rs:297`. In the drawn screen, the side panel's bottom border `└──┘` sits one row higher than normal, on the row where `Merges into main` belongs, and the row under it is blank. That is the notice band partway open, not a layout bug in QUEUE.

The sequence in `channel_queue_clear.rs`:

- The first `click_clear` clicks the trash button. `send_queue_action` (`app/apps/channels/queue.rs`) posts the warning notice "Clear the merge queue's finished history? … Press y to confirm". `Notifications::raise` starts moving the border at `Instant::now()` (`app/notifications.rs`).
- Pressing `n` posts "Cancelled", which waits behind that notice.
- The second `click_clear` draws a frame. `notice_band` (`renderer/hud/notice.rs`) asks `Notifications::band`, which eases the border up over `MOVE` (200 ms) on the real clock. After about 12 ms the lift rounds to one row. `render_band` then draws the raised `└──┘` over the panel's last row, the docked target row with its buttons. `on_target` finds no `Merges into` and panics.

On an idle machine the second frame comes well within 12 ms, so the lift rounds to zero and the test passes. Under three parallel full-crate runs it sometimes doesn't. The cause is the same kind as the earlier flakes: a real-clock animation read between two test frames.

## Where the fix goes

The app does what it is designed to do. `notice.rs` says the panel keeps its height and the band's border is drawn over its bottom rows. So a user who clicks again right after pressing `n` would also find the row covered until the notice goes. Only the test is at fault: it clicks a row that a notice may be covering, depending on wall time. The test is the right place for the fix. Changing how notices cover docked rows would be a design change outside this task.

In `crates/ui/aura-ui-terminal/src/renderer/tests/channel_queue_clear.rs`, `test_clearing_the_history_asks_first_and_sends_one_action_on_y` will:

- Assert, after the first click, that `app.notification()` is the warning containing `Press y to confirm`. After `n`, assert that it is `Cancelled`. These add checks and loosen none.
- Before the second click, call `app.notifications.rewind(Duration::from_millis(50))`. A loaded machine would see that much time pass, so the band is past the one-row point on every run. A comment says why.
- Then call `app.clear_notification()`, as a user waits for the notice to go, and click again. `dismiss` with the phase still `Moving` drops the visible notice and moves the border down from the last frame's lift, which is 0. On the next frame, `band` sees `from == to` and closes the band. No time-dependent state is left, and no sleep is used.

Because of the rewind, removing the `clear_notification()` line makes the test fail on every run with the original message. That is the deterministic proof of the cause.

## Showing it

- **Before the fix:** add only the rewind line, run `cargo test -p aura-ui-terminal --lib channel_queue_clear::`, and capture the deterministic `"Merges into" not in:` failure.
- **After the fix:** run the same command and show it passing.
- **Stress run:** repeat 25 rounds of three full-crate test binaries in parallel (75 runs), as for the baseline, and report failures. The baseline had 1 failure in 75.

## Checks and shipping

- Run `cargo fmt --all -- --check` and `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings` from `repos/aura-harness`, then `bash scripts/check_file_size.sh`.
- Add the changelog entry `repos/aura-harness/changelog.d/flaky-channel-queue-clear-test-rus457.md`, titled "The QUEUE clear-history test no longer fails in a busy test run", with a `##### Fixed` note on the cause.
- The current branch `aura/flaky-channel-queue-clear-test-rus457` is already this task's fresh branch off main, so the work stays on it. Ship it with `git_ship`.

## Decisions

- Fix the test, not the app, because covering the panel's bottom rows with the notice is documented behavior.
- Keep the 50 ms rewind in the final test so the slow-machine timing runs every time, instead of only proving it once by hand.
