---
name: Split aura-desktop shell tests under 500 lines
overview: Turn the 532-line `shell/tests.rs` into a `shell/tests/` module directory, one file per concern, as a pure move so the file-size check passes again on main.
created_at: 2026-12-04T02:26:43Z
author: 83ff6aa239923cfc0acb5a49740b8d6c45f68e116f1f4d369007d2c3ae46919c
model: claude/claude-opus-5-5
machine: aura-rus307-83ff
todos:
- id: baseline
  content: Record the `shell::tests` test list before the move
  status: pending
- id: move
  content: Create shell/tests/{mod,frames,pacing,effects}.rs and git mv dock_tests/stream_tests into tests/dock.rs and tests/stream.rs
  status: pending
- id: verify
  content: Run file-size check, fmt, clippy -D warnings, and cargo test -p aura-desktop; compare test lists
  status: pending
- id: changelog
  content: Add changelog.d entry for the branch
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship
  status: pending
---

# Split aura-desktop shell tests under 500 lines

Turn the 532-line `shell/tests.rs` into a `shell/tests/` module directory, one file per concern, as a pure move so the file-size check passes again on main.

## Todos

- [ ] Record the `shell::tests` test list before the move
- [ ] Create shell/tests/{mod,frames,pacing,effects}.rs and git mv dock_tests/stream_tests into tests/dock.rs and tests/stream.rs
- [ ] Run file-size check, fmt, clippy -D warnings, and cargo test -p aura-desktop; compare test lists
- [ ] Add changelog.d entry for the branch
- [ ] Ship through the merge queue with git_ship

<!-- end of generated header: edit below -->

## What is wrong today

`repos/aura-harness/crates/surface/aura-desktop/src/shell/tests.rs` is 532 lines since commit a49bba48 (the spinner fix, which added `a_late_frame_still_turns_the_spinner`), so `bash repos/aura-harness/scripts/check_file_size.sh` fails on main. The file holds the shared test support that about 25 other test modules import as `crate::shell::tests::{stage, Stage, afresh, afresh_from}`. It also holds 15 tests and pulls in two siblings through `#[path = "dock_tests.rs"]` and `#[path = "stream_tests.rs"]`.

## The split

`shell/mod.rs` keeps `#[cfg(test)] mod tests;`, which resolves to `shell/tests/mod.rs` once the file moves. Every existing `crate::shell::tests::...` path keeps working, and so do `super::tests` in `bench/mod.rs` and `super::super::tests` in `keys.rs`. The new layout:

- `tests/mod.rs` keeps the shared support exactly as written: the imports, the `impl Shell` with `text` and `shown_text`, `Stage`, `stage()`, `agent()`, `impl Stage`, `afresh` and `afresh_from`. It also declares the child modules. That comes to about 190 lines.
- `tests/frames.rs` gets the frame and command tests: `the_first_frame_fills_the_window_with_the_ui`, `commands_reach_the_tabs_and_ask_for_a_frame`, `commands_for_a_chat_off_screen_ask_for_no_frame` and `a_denser_display_draws_the_same_grid_with_more_pixels`.
- `tests/pacing.rs` gets the wake-up and animation tests: `an_idle_window_wakes_once_a_second_and_looks_the_same`, `a_working_agent_steps_its_animation_twice_a_tick`, `a_late_frame_still_turns_the_spinner`, `an_agent_at_work_in_a_tab_behind_leaves_the_tab_in_front_still`, `a_busy_window_steps_its_animation_only_with_the_tick`, `a_notification_steps_the_animation_twice_with_the_tick`, `a_notice_draws_every_frame_while_it_moves_and_wakes_the_window_to_go` and `the_cursor_blinks_only_while_the_window_has_the_keyboard`. That comes to about 230 lines.
- `tests/effects.rs` gets the effect tests: `a_bell_asks_for_attention` and `the_attach_button_opens_the_file_picker_and_picked_files_attach`.
- `shell/dock_tests.rs` moves to `tests/dock.rs` and `shell/stream_tests.rs` moves to `tests/stream.rs`, both by `git mv`, and the `#[path]` attributes go. Their `use super::stage`, `use super::{afresh, stage}` and `super::super::keys::Press` paths still resolve to the same items, because the parent module is still `shell::tests`.

Each new child file starts with a one-line `//!` doc saying what it covers, then `use super::*;` plus whatever it needs on top, such as `std::time::Duration` and `aura_ui_terminal::{AnimationPace, Load}`. The glob brings in `stage`, `agent` and the chained `shell` imports (`TICK`, `ANIMATION`, `BLINK`, `MAX_SHOWN_STEPS`, `Effect`, `Tabs`, `Tab`, `Size`, `UiCommand` and `mpsc`). Test bodies are copied byte for byte; none is renamed, changed or dropped. The spinner logic in `shell/` is not touched.

## Checking it

These run from `repos/aura-harness`:

- `bash scripts/check_file_size.sh` passes.
- `cargo fmt --all -- --check` is clean.
- `cargo clippy --workspace --all-targets -- -D warnings` is clean. It also flags any import left unused in `tests/mod.rs` once the tests move out, which should not happen because the support uses all of them.
- `cargo test -p aura-desktop` passes. The test count before and after must match: run `cargo test -p aura-desktop shell::tests -- --list` before and after the move.

Last, add `repos/aura-harness/changelog.d/split-aura-desktop-shell-tests-under-500-rus307.md` with a one-line entry and ship with `git_ship`.
