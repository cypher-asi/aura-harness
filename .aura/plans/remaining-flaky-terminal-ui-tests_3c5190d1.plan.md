---
name: Remaining flaky terminal UI tests
overview: Put the wheel gesture and the chat jump's flash on a clock tests can hold, count the drag test's work instead of timing it, and hold the frame clock in any multi-draw golden helper a simulated slow clock shows can drift, with before and after load counts.
created_at: 2026-12-06T09:45:20Z
author: 6f81538053894750702ee4a977e66ae3063a1c11297203826d0aa7f1547c1986
model: claude/claude-opus-5-5
machine: aura-rus620-6f81
todos:
- id: start
  content: git_start_task for the branch; remove stray phase2_bin
  status: pending
- id: input-clock
  content: Add App::input_now and run the wheel gesture on it; hold the clock in gesture tests and add a gap test
  status: pending
- id: jump-flash
  content: Put chat jump waits and flash on input_now/frame clock; hold the clock in history_app and the plan-jump helper
  status: pending
- id: drag-work
  content: Add test-only work counter to canvas Index and rewrite the drag cost test to count work
  status: pending
- id: faketime-audit
  content: Run the suite under faketime x50/x200, fix golden helpers or code that drift, list the rest
  status: pending
- id: measure
  content: Re-run the heavy load harness for after counts
  status: pending
- id: checks
  content: fmt, clippy -D warnings, file-size check, aura-ui-terminal and aura-desktop tests
  status: pending
- id: ship
  content: Write the changelog entry, git_ship, and report once landed
  status: pending
---

# Remaining flaky terminal UI tests

Put the wheel gesture and the chat jump's flash on a clock tests can hold, count the drag test's work instead of timing it, and hold the frame clock in any multi-draw golden helper a simulated slow clock shows can drift, with before and after load counts.

## Todos

- [ ] git_start_task for the branch; remove stray phase2_bin
- [ ] Add App::input_now and run the wheel gesture on it; hold the clock in gesture tests and add a gap test
- [ ] Put chat jump waits and flash on input_now/frame clock; hold the clock in history_app and the plan-jump helper
- [ ] Add test-only work counter to canvas Index and rewrite the drag cost test to count work
- [ ] Run the suite under faketime x50/x200, fix golden helpers or code that drift, list the rest
- [ ] Re-run the heavy load harness for after counts
- [ ] fmt, clippy -D warnings, file-size check, aura-ui-terminal and aura-desktop tests
- [ ] Write the changelog entry, git_ship, and report once landed

<!-- end of generated header: edit below -->

## What the load run shows today

I built the `aura-ui-terminal` lib tests on main (after RUS599's PRs 769 and 781) and ran the whole suite 96 times. Each round ran 16 copies at once with `--test-threads 32` next to 8 busy-loop burners on a 4-core box (`/tmp/load.sh`). **86 of the 96 runs failed.** The failures:

| Test | Failures in 96 | Why |
|---|---|---|
| `renderer::todo_drawer::tests::gesture::a_gesture_started_in_the_drawer_never_scrolls_the_chat` | 86 | Each notch is followed by a full draw. On a loaded box that draw takes longer than `GESTURE_GAP` (200 ms), so the next notch starts a new gesture over the chat. |
| `renderer::tests::channel_history::test_the_jump_flash_clears_on_its_own_and_a_repeat_click_restarts_it` | 2 | The jump's flash starts at `Instant::now()` while drawing and is checked against `Instant::now()` afterwards. It runs out once more than `JUMP_FLASH` passes between the two. |
| `renderer::tests::channel_history::test_a_click_jumps_the_chat_back_to_the_message_and_lights_it` | 1 | Same cause. |

The six tests from RUS581's earlier runs (queue panel show less, flow goldens, member rotation, panel border toggles, panel borders, context menu popups) did not fail. RUS599's first commit (`30d63c32c`) already holds the clock in their helpers. I'll check them again in the final run and report them as fixed there. `dragging_through_a_large_graph_costs_what_it_touches` did not fail in this run, but it compares wall-clock times, so it can still fail under load.

## An input clock tests can hold

Input handlers read `Instant::now()`. I'll add `App::input_now()` next to `next_frame_time` in `app/tab_swipe.rs`. It returns the time of the input being handled: the system clock, or the held frame clock once a test calls `hold_frame_time`. That gives tests one clock to hold and move with `set_frame_time`, for frames and input alike. The front ends never hold the clock, so for users `input_now()` is `Instant::now()` exactly as today.

- In `app/wheel_gesture.rs`, `route_wheel` stamps notches with `input_now()`, and `wheel_gesture_on` measures the gap against it instead of `elapsed()`.
- In `renderer/todo_drawer/tests/gesture.rs`, `chat_under_drawer` holds the clock. The drawer test ends its gesture by moving the held clock past `GESTURE_GAP` instead of calling `end_wheel_gesture`, so it exercises the real gap path.
- I'll add one test showing a pause shorter than the gap keeps the gesture and a pause of the gap ends it.

## The jump flash on the frame clock

In `app/chat_jump.rs`, the jump follows the pattern RUS599 used for the chat's loading wait:

- `request_chat_jump` and `request_typed_jump` stamp `asked` with `input_now()`.
- `pending_chat_jump` and `resolve_typed_jump` measure `JUMP_WAIT` against `next_frame_time()`.
- `land_chat_jump` runs inside the frame, so it starts the flash at `frame_now()`.
- `chat_flash()` checks against `next_frame_time()`, and the two drawing call sites (`renderer/chat_panel/rows.rs` and `app/host_chat.rs`) use `chat_flash_at(app.frame_now())`.

Without a held clock, all of these are the system clock at the same moments as today. The desktop already sets the frame time each frame and paints the flash at that time, so its flash now starts on the same clock it is painted on.

`history_app` in `renderer/tests/channel_history.rs` holds the clock, which also covers the typed-jump tests that share it. I'll check `app/tests/channel_history_plan.rs`'s helper and hold it there too.

## Counting the drag's work instead of timing it

`canvas/index.rs` gets a `#[cfg(test)]` thread-local counter, `work`, of bucket entries the index touches:

- entries scanned in `nodes_in` and `edges_in`;
- entries retained over or pushed in `move_node`, `place_edge` and `unplace_edge`;
- every placement in `Index::new`.

Outside tests the hook compiles to nothing. `dragging_through_a_large_graph_costs_what_it_touches` in `canvas/drag_tests.rs` then counts, deterministically, the same 200 drag steps (press plus drags, not the release's rebuild). It asserts two things:

- The steps touch exactly as many entries through 20,000 nodes as through 2,000. Everything beyond the screen is the same, so this is a stricter check of "costs what it touches" than the old one.
- They touch fewer entries than one rebuild of the 20,000-node graph, which keeps the old comparison in counts.

The `Instant` and `Duration` imports go if nothing else uses them.

## Finding goldens that drift on a slow clock

Sampling load alone is slow at finding the rare drifters. So I'll install `faketime` (`sudo apt-get install -y faketime`) and run the suite with time sped up, for example `faketime -f '+0 x50'` and `x200`. Every real millisecond between draws then looks like a slow machine, the same way every run.

For each golden test that fails only that way (named goldens through `check_in`, and witnessed screens in watched modules, especially the menu and dialog screens drawn after earlier frames), I'll:

- hold the frame clock in its helper, as RUS599 did; or
- move the time-based thing it shows onto `frame_now` or `next_frame_time` when production code reads the system clock while drawing.

Goldens are re-recorded only if the output truly changed, which I don't expect. Tests that fail under `faketime` because they measure a real-time budget by design (frame pacing, intake budgets, notifier timeouts) are not golden drift. I'll fix them when it is clearly the same pattern; otherwise I'll name each one and why in the report.

## Housekeeping

- RUS599's commit `b60099327` added a 36 MB build artifact, `phase2_bin`, at the repository root. Nothing references it, so I'll delete it in this branch and mention that in the report. It stays in history, so nothing is lost.
- The changelog entry goes in `repos/aura-harness/changelog.d/remaining-flaky-terminal-ui-tests-rus620.md`, under Fixed, with the before and after counts.

## Checks and shipping

- Re-run the same load harness, at least 96 full-suite runs, plus a targeted run of the previously flaky modules, and record after counts.
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, and `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, all from `repos/aura-harness`.
- Ship with `git_ship` and report once the PR lands, naming anything still flaky and why.

## Decisions

- **One clock for tests.** Tests hold one clock for frames and input instead of having a separate settable input clock. A held clock already means "no time passes", and front ends never hold it, so users see no change.
- **Stricter drag assertion.** The drag test compares work counts across graph sizes as well as against a rebuild. This is stricter than the old timing check, not looser.
- **No blanket hold.** I won't hold the clock in every render helper, because tests that age things against `Instant::now()` would shift. Only helpers shown to drift get held.
