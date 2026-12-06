---
name: Deterministic desktop blink and hover tests
overview: Both flaky aura-desktop tests compare pixels of frames drawn at different real times, while part of the terminal UI they render still runs on the real clock; under CPU load the test outlives a real-time delay and a later frame differs. Pin that real-clock state in the test stage so the frames depend only on the fake clock, with a regression test that ages the real clock deterministically.
created_at: 2026-12-05T04:57:43Z
author: 6b7825089cc251e679d48518579dc8391717d2fab758a8a52e2f995efd25686a
model: claude/claude-opus-5-5
machine: aura-rus452-6b78
todos:
- id: diagnose
  content: Reproduce with a temporary 300 ms sleep and diff shown_text to name the real-clock element in each test
  status: pending
- id: helper
  content: 'Add a #[doc(hidden)] settle/backdate helper for the real-clock waits on App in aura-ui-terminal'
  status: pending
- id: stage
  content: Settle those waits in the desktop Stage (stage/seed/pixels) so compared frames ignore real time
  status: pending
- id: regression
  content: Add a sleep-free desktop regression test that ages the real-clock waits and asserts frames stay equal
  status: pending
- id: verify
  content: Run both tests 20x and full aura-desktop tests 3x under busy-loop load; fmt, clippy, file-size check
  status: pending
- id: ship
  content: Write changelog.d entry and git_ship; report the cause to COO2
  status: pending
---

# Deterministic desktop blink and hover tests

Both flaky aura-desktop tests compare pixels of frames drawn at different real times, while part of the terminal UI they render still runs on the real clock; under CPU load the test outlives a real-time delay and a later frame differs. Pin that real-clock state in the test stage so the frames depend only on the fake clock, with a regression test that ages the real clock deterministically.

## Todos

- [ ] Reproduce with a temporary 300 ms sleep and diff shown_text to name the real-clock element in each test
- [ ] Add a #[doc(hidden)] settle/backdate helper for the real-clock waits on App in aura-ui-terminal
- [ ] Settle those waits in the desktop Stage (stage/seed/pixels) so compared frames ignore real time
- [ ] Add a sleep-free desktop regression test that ages the real-clock waits and asserts frames stay equal
- [ ] Run both tests 20x and full aura-desktop tests 3x under busy-loop load; fmt, clippy, file-size check
- [ ] Write changelog.d entry and git_ship; report the cause to COO2

<!-- end of generated header: edit below -->

## What I found

Both tests are reproducible on demand, not random. On this 4-core machine each test takes about 0.12 s alone and passes. With six busy loops running next to it, each takes 0.22 to 0.32 s and fails in 5 of 5 or 6 runs. Both fail on the same kind of check:

- `shell::tests::pacing::the_cursor_blinks_only_while_the_window_has_the_keyboard` fails at `pacing.rs:217`, `assert!(on == stage.pixels(), "solid without the keyboard")`.
- `shell::pointer::tests::window::hovering_a_box_lights_it_and_asks_for_a_frame` fails at `window.rs:110`, `assert!(plain == stage.pixels())`.

Each check compares the pixels of the first frame with a frame drawn later. The shell runs on the test's fake clock (`Stage::now`), but the `aura-ui-terminal` App it renders still reads `Instant::now()` in several places. The comment at `shell/tests/pacing.rs:182` already notes this. The strongest suspect is `LOADING_DELAY` (150 ms, `app/run_log/mod.rs:125`). Text such as "Loading files…" (`App::files_empty_text`, which starts its wait on the first frame drawn) or the chat's "Loading…" appears once 150 ms of real time has passed since the first frame. That window sits between the 0.12 s unloaded run and the 0.25 s loaded run, which explains why both tests pass alone and fail under parallel load. The hover test has no agent seeded, so its changing element may be a different real-clock element with the same kind of delay. The first build step confirms which one.

There is no shared global state involved. A single test run alone under CPU load reproduces the failure, so the cause is time and not other tests.

## Phase 1: Confirm exactly what changes

- Temporarily add `std::thread::sleep(Duration::from_millis(300))` before the failing comparison in each test. This turns the flake into a reliable failure.
- Print a diff of `stage.shell.shown_text()` (and `text()`) between the two frames to name the real-clock element in each test. Remove the sleep and the printing afterwards.

## Phase 2: Fix it in the test stage, not the app

The App is behaving as designed: on a real screen, a wait longer than `LOADING_DELAY` should say it is loading. What is wrong is that the desktop test stage lets real time leak into frames it compares on a fake clock. Making the App's loading delays follow the desktop's frame clock (`set_frame_time`) is the alternative. I reject it because ticks run between frames without a frame time, so an idle window would stop drawing the "Loading…" message, which would be a regression in real use.

The fix:

- In `aura-ui-terminal`, add a `#[doc(hidden)]` pub helper on `App`, next to `settle_notification` and `settle_tab_swipes`. It settles the real-clock waits the culprit uses, for example by backdating the wait start (`files.waiting_since`, `chat_loading_since` or whichever Phase 1 names) by `LOADING_DELAY`. That way the frame shows the settled state from the first frame on and never changes with real time. Per the repo rules, this helper is compiled in, not behind a feature or `cfg(test)`.
- Call it from the desktop `Stage`: in `stage()`/`Stage::seed` in `shell/tests/mod.rs` (the pointer tests reuse this stage), or right before the first frame `Stage::pixels` draws. That way every pixel comparison in the desktop suite is independent of real time. If the wait only starts on the first draw, settle it inside `Stage::pixels`/`draw` before each frame.
- Leave every assertion in both tests unchanged: the cursor still has to blink only while focused, and hover still has to light the box and go back to the plain frame.

## Phase 3: Regression test without sleeps

- Add one desktop test, in the stage's tests (for example `shell/tests/frames.rs`). It draws a frame, ages the App's real-clock waits by more than `LOADING_DELAY` through the same kind of backdating helper (no sleep), draws again on the same fake `now`, and asserts the pixels are equal. Without the Phase 2 fix it fails, because the loading text appears. With the fix it passes.
- If a different real-clock element turns up for the hover test, the regression test covers it the same way.

## Phase 4: Verify under load and ship

- Run both tests 20 times each under six `timeout 60 sh -c 'while :; do :; done'` busy loops. All runs must pass.
- Run the full `cargo test -p aura-desktop` at least 3 times, with and without the busy loops. Also run `cargo test -p aura-ui-terminal` for the new helper.
- Run `cargo fmt --all -- --check`, `cargo clippy -p aura-desktop -p aura-ui-terminal --all-targets -- -D warnings`, and `bash scripts/check_file_size.sh`.
- Add a changelog entry at `repos/aura-harness/changelog.d/flaky-desktop-cursor-blink-test-rus452.md`, then `git_ship`.
- In the report: if the loaded full run exposes other pixel-comparison tests failing the same way, they are fixed by the same stage change, or listed if they are not.
