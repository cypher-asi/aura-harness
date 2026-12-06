---
name: Deterministic command intake tests
overview: Stop `commands_left_for_want_of_time_are_applied_next_in_order` (and a sibling test with the same latent flaw) from depending on the wall clock; the streaming-reply test is already pinned on main and needs nothing.
created_at: 2026-12-05T07:41:39Z
author: 0e1d1b4def1933dee236ffbfb8ba8f79aa8aa15ce4bbda82dbbaf683a381fcdc
model: claude/claude-opus-5-5
machine: aura-rus467-0e1d
todos:
- id: stress-before
  content: Build the test binary and run the command_intake/frame_notes stress loop under CPU load on the unfixed tree
  status: pending
- id: fix-intake-test
  content: Use receive_commands_for(Duration::MAX) in app/tests/command_intake.rs and reword its comment
  status: pending
- id: fix-frame-notes
  content: Use receive_commands_for(Duration::MAX) in app/frame_notes.rs test
  status: pending
- id: stress-after
  content: Repeat the same stress loop on the fixed tree and record counts
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, crate tests and the file size script
  status: pending
- id: changelog-ship
  content: Write the changelog.d fragment and git_ship
  status: pending
---

# Deterministic command intake tests

Stop `commands_left_for_want_of_time_are_applied_next_in_order` (and a sibling test with the same latent flaw) from depending on the wall clock; the streaming-reply test is already pinned on main and needs nothing.

## Todos

- [ ] Build the test binary and run the command_intake/frame_notes stress loop under CPU load on the unfixed tree
- [ ] Use receive_commands_for(Duration::MAX) in app/tests/command_intake.rs and reword its comment
- [ ] Use receive_commands_for(Duration::MAX) in app/frame_notes.rs test
- [ ] Repeat the same stress loop on the fixed tree and record counts
- [ ] Run fmt, clippy -D warnings, crate tests and the file size script
- [ ] Write the changelog.d fragment and git_ship

<!-- end of generated header: edit below -->

## Why the command intake test fails

`App::receive_commands` (in `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/intake.rs`) applies queued agent commands until `COMMAND_BUDGET` (4 ms of real time) has passed, always applying at least one. That is the intended design: under load the frame loop sees `commands_behind()` and takes the rest without waiting. The app is right.

The test's second half queues two commands (" four", " five") and calls `app.receive_commands()` once, then asserts nothing is left waiting. If the test thread is descheduled or slowed for 4 ms after the first command (likely with 6 parallel crate runs on 4 cores), the budget runs out, one command stays queued, and `commands_waiting()` is 1 at `command_intake.rs:39`. That matches the reported `left: 1`.

The same flaw sits in `app/frame_notes.rs`'s `what_happens_on_screen_between_frames_is_noted_once`: it queues three commands and calls `receive_commands()` once, then asserts the notes from all three. No other test queues more than one command before a single `tick()`/`receive_commands()` (checked `renderer/tests/chat_view.rs`, `terminal/tests.rs`, `tests/it/ui_load.rs`, `tests/ui_memory.rs`: they send one at a time or call `process_command` directly), so they are safe because one command is always applied.

## The fix

The tests need everything applied, not a particular machine speed. `receive_commands_for(budget)` is already `pub(super)` and visible to both tests. With `Duration::MAX` the check `started.elapsed() >= budget` can never be true, so every waiting command is applied, deterministically.

- In `app/tests/command_intake.rs`, replace `app.receive_commands()` with `app.receive_commands_for(Duration::MAX)` and reword the comment to "With time to spare, all that wait are applied at once, in order." All assertions stay as they are. The first half (`Duration::ZERO`, one per call) is already deterministic because `elapsed() >= 0` always holds.
- In `app/frame_notes.rs`, replace `app.receive_commands()` the same way (import `std::time::Duration` in the test module), with a short comment saying the test is about noting, not the intake budget.

No production code changes. No sleeps, no loosened assertions.

## The streaming-reply test

On current main, `renderer/chat_lines/stream/tests.rs` `the_chat_shows_a_streaming_reply_as_it_will_once_it_is_done` already builds its messages with `sent(...)` and its caches with `pinned_cache()` (commit `ddfcc8472e`, RUS463), which fix the message time and the header clock at 2024-11-27 20:31 +01:00. It is already pinned, so it is skipped; the report says so.

## Stress run before and after

Reproduce on the unfixed tree first, then repeat after the fix with the same load:

- Build once: `cargo test -p aura-ui-terminal --lib --no-run` and take the test binary path.
- Start CPU hogs that oversubscribe the 4 cores (about 12 `sh -c 'while :; do :; done'` loops in the background) so the 4 ms budget gets preempted, then run the binary filtered to `command_intake::` and `frame_notes::` back to back for a fixed count (about 3,000 iterations or a few minutes), counting failures. Kill the hogs afterwards.
- Run the same loop after the fix and record both counts. If the failure does not reproduce before the fix, say so in the report and explain from the code why the fix removes the dependency.

## Checks and shipping

- `cargo fmt`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` from `repos/aura-harness`, and `bash repos/aura-harness/scripts/check_file_size.sh`.
- Changelog fragment `repos/aura-harness/changelog.d/flaky-command-intake-and-stream-tests-rus467.md` in the same style as the RUS463 entry, with the stress counts.
- Work on the current branch `aura/flaky-command-intake-and-stream-tests-rus467` (already off the latest main and named for this task), then `git_ship`.
