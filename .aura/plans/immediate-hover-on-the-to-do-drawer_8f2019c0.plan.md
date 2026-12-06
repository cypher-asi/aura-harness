---
name: Immediate hover on the TO-DO drawer
overview: The desktop draws a frame only when App::handle_mouse reports that the screen changed. That report leaves out the TO-DO item under the pointer, so the item's highlight waits for some unrelated later frame. The plan is to measure this, add the missing state at the shared App level, and guard the fix with a test that counts frames requested per move.
created_at: 2026-12-05T00:46:01Z
author: 04486326aa260d18898221ae825778663c0911f4b520344e739d8803ae898e71
model: claude/claude-opus-5-5
machine: aura-rus409-0448
todos:
- id: bench
  content: Add shell/bench/hover.rs (hover_timings) and record before numbers for TO-DO and QUEUE
  status: pending
- id: fix
  content: Include hovered_item in todo_drawer_pointer_state so handle_mouse reports item hover changes
  status: pending
- id: audit
  content: Audit other renderer-read hover state against handle_mouse's snapshot; fix any gap found
  status: pending
- id: tests
  content: Add aura-ui-terminal handle_mouse test and desktop frames-per-hover test (todo_hover.rs)
  status: pending
- id: after
  content: Rerun the bench for after numbers; fmt, clippy, tests, file-size check
  status: pending
- id: ship
  content: Add changelog fragment and git_ship
  status: pending
---

# Immediate hover on the TO-DO drawer

The desktop draws a frame only when App::handle_mouse reports that the screen changed. That report leaves out the TO-DO item under the pointer, so the item's highlight waits for some unrelated later frame. The plan is to measure this, add the missing state at the shared App level, and guard the fix with a test that counts frames requested per move.

## Todos

- [ ] Add shell/bench/hover.rs (hover_timings) and record before numbers for TO-DO and QUEUE
- [ ] Include hovered_item in todo_drawer_pointer_state so handle_mouse reports item hover changes
- [ ] Audit other renderer-read hover state against handle_mouse's snapshot; fix any gap found
- [ ] Add aura-ui-terminal handle_mouse test and desktop frames-per-hover test (todo_hover.rs)
- [ ] Rerun the bench for after numbers; fmt, clippy, tests, file-size check
- [ ] Add changelog fragment and git_ship

<!-- end of generated header: edit below -->

## How hover reaches the screen today

The desktop window draws a frame only while `Shell::dirty` is set (`shell/window/pacing.rs`). When the pointer moves over the grid, `Shell::point_grid` (`crates/surface/aura-desktop/src/shell/pointer/mod.rs`) sends a `Moved` event to the terminal UI each time the pointer enters a new cell. It calls `settle`, which sets `dirty`, only when `App::handle_mouse` returns true.

`App::handle_mouse` (`crates/ui/aura-ui-terminal/src/app/mouse.rs`) decides that return value by comparing a snapshot of pointer state taken before the event with one taken after. For the to-do drawer, the snapshot uses `todo_drawer_pointer_state` (`app/todo_drawer/mod.rs`, line 210). That function covers the header, history, maximize and `+N more` flags. It leaves out `hovered_item`, which is the field the renderer reads to fill the hovered item's rows (`renderer/todo_drawer/mod.rs`, `draw_rows`).

So a move onto an item, off it, or from one item to the next changes the highlight state, but `handle_mouse` returns false. The desktop then asks for no frame. The highlight appears only when some unrelated frame comes along, such as the spinner, the in-progress timer or a streamed chunk. That is the lag the user sees.

QUEUE does not have this problem, because `queue_pointer_state` includes the hovered row (`QueueSpot::Row`). The terminal front end (`terminal/mod.rs`) ignores the return value and redraws anyway, which is why only the desktop shows the bug.

The root cause is therefore not slow work on each move. It is a frame that never gets requested. The steps below confirm this with numbers before changing anything.

## Phase 1: Measure first

- Add an ignored benchmark, `crates/surface/aura-desktop/src/shell/bench/hover.rs`, and register it in `bench/mod.rs`. It sets up a channel with to-dos assigned to members (as `channel_with_todos` does in `pointer/tests/todo_rows_open_agent.rs`) and calls `pointer_moved` over every cell of the drawer's item rows, top to bottom.
- For each move, the benchmark records three things: the time `pointer_moved` takes, whether it asked for a frame (`shell.dirty()`), and the time of the `frame()` that follows when one was asked for. It also counts how many moves changed which item is lit (`todo_hovered_item`) and how many of those asked for a frame.
- The same loop runs over QUEUE's rows for comparison.
- Run it with `cargo test --release -p aura-desktop -- --ignored --nocapture hover_timings` and keep the "before" output.

The expected "before" result: lit-item changes across the rows, but zero frames asked for. Move time and frame time should both be small, which rules out heavy per-move work.

If the numbers instead show a slow move (more than about 1 ms) or a slow frame (more than about 8 ms), investigate that path as well before deciding on the fix.

## Phase 2: Fix at the shared level

- Include `hovered_item` in `todo_drawer_pointer_state`, so its return type becomes `([bool; 5], Option<usize>)`. `handle_mouse` then reports any change to the lit item, and the desktop asks for exactly one frame for it. This is a fix to the shared change report in `App`, not a throttle or delay.
- Keep the edit to those few lines in `todo_drawer/mod.rs`. RUS408 is working on drag-to-select in the same panels. The file is at 473 lines and must stay under 500.
- Audit the other hover state the renderer reads against the snapshot in `handle_mouse`: the flow's `fold_hover`, the image viewer's `hover`, the shell's `hover`, the plan bar, and the entry modal's `hovered`. Any field that a `Moved` event changes but the snapshot leaves out gets the same fix and its own test. If nothing is missing, the report says so.

## Phase 3: Guard against regressions

- In `crates/ui/aura-ui-terminal/src/app/tests/channel_todo_drawer_agents.rs`, add a test that uses two items assigned to RE36 and RE37. Moving from one item to the other makes `handle_mouse` return true. Moving onto an item from a blank row returns true. Moving within the same item returns false.
- In the desktop, add `pointer/tests/todo_hover.rs` (registered in `pointer/tests/mod.rs`) that reuses `channel_with_todos`. After a frame, moving the pointer onto the `Chore 0` row must set `shell.dirty()` exactly once. Moving off it must set it again. A second move within the same row must not set it.
- These tests count frames requested per hover rather than timing anything, so they are deterministic. Run the benchmark again and keep the "after" numbers.

## Wrap-up

- Add the changelog fragment `repos/aura-harness/changelog.d/<branch-suffix>.md`.
- Run `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, plus `bash scripts/check_file_size.sh`.
- Ship through `git_ship`.
- The report states the cause in plain words, with the before and after benchmark numbers.
