---
name: Deterministic to-do drawer tests
overview: 'Both flaky tests in aura-ui-terminal read the wall clock indirectly: the hover test through the drawer''s merge times, the show_less test through the FILES tab''s loading delay. Pin both clocks in the tests (with a small test hook on App for the drawer''s clock) so whole-screen comparisons only see what the test changed.'
created_at: 2026-12-05T05:18:38Z
author: 3ffebb7ba21865222999b30bf33910a33508ab95067cdfabeb3d34d784533f67
model: claude/claude-opus-5-5
machine: aura-rus454-3ffe
todos:
- id: clock
  content: 'Add Ticks.clock, App::unix_now and #[cfg(test)] pin_clock; use unix_now in rows.rs entry_lines'
  status: pending
- id: merges-tests
  content: Pin the clock in todo_drawer_merges.rs drawer_app/drawer_queue and the two tests that build their own queue
  status: pending
- id: files-delay
  content: Backdate the FILES wait in todo_drawer tests' rows_of (and maximize's screen helper if it compares frames)
  status: pending
- id: verify
  content: Loop hover alone 300x and full crate 3-parallel x30; fmt, clippy -D warnings, file-size check
  status: pending
- id: ship
  content: Write changelog.d fragment and git_ship
  status: pending
---

# Deterministic to-do drawer tests

Both flaky tests in aura-ui-terminal read the wall clock indirectly: the hover test through the drawer's merge times, the show_less test through the FILES tab's loading delay. Pin both clocks in the tests (with a small test hook on App for the drawer's clock) so whole-screen comparisons only see what the test changed.

## Todos

- [ ] Add Ticks.clock, App::unix_now and #[cfg(test)] pin_clock; use unix_now in rows.rs entry_lines
- [ ] Pin the clock in todo_drawer_merges.rs drawer_app/drawer_queue and the two tests that build their own queue
- [ ] Backdate the FILES wait in todo_drawer tests' rows_of (and maximize's screen helper if it compares frames)
- [ ] Loop hover alone 300x and full crate 3-parallel x30; fmt, clippy -D warnings, file-size check
- [ ] Write changelog.d fragment and git_ship

<!-- end of generated header: edit below -->

## What I found

Both tests live in `crates/ui/aura-ui-terminal` and both are reproducible. Run on their own, they fail about 6 times in 100 (hover). Run under load (three full runs of the crate side by side, 30 rounds), the show_less test failed 26 times and the hover tests 16 times. Neither is a drawer bug: each test compares whole frames drawn at different moments, and something on screen depends on the wall clock.

**`renderer::tests::todo_drawer_hover`** (both tests). `drawer_app()` in `renderer/tests/todo_drawer_merges.rs` builds the merge queue from `chrono::Utc::now()`. Waiting merge `q9` starts at `now + 14 * 60`. The drawer draws its second row with `renderer/todo_drawer/rows.rs` `entry_lines`, which reads `chrono::Utc::now().timestamp()` itself, and `rows/merge.rs` `waiting` floors `(starts - now) / 60`. So the row reads `~14 min` only while the clock is still in the setup's second. At the next second it reads `~13 min`. The test draws about 120 frames over 0.1 to 1 s, so whenever that tick falls between an "off" and an "on" draw, it reports "the pointer at (x, y) moved text". Every captured failure differs only in that row (`~14 min` vs `~13 min`). The other test in the file, which asserts `~14 min` right after setup, has the same risk in a smaller window.

**`renderer::todo_drawer::tests::show_less::a_long_list_loads_as_it_scrolls_and_less_brings_back_its_count`**. It fails at `show_less.rs:158` (`assert_eq!(tall(&mut app), first)`). The only differing row is in the side column: `Loading files…`. A bare `App::new()` has no sandbox root, so the FILES tab waits for its files. `app/files_tree.rs` `files_empty_text` shows nothing for `LOADING_DELAY` (150 ms) and then shows `Loading files…`. The test scrolls 60 items through many full frames, so under load it runs past 150 ms between its first frame and its last. The other whole-screen comparisons in the drawer tests (`alt_m_expands_and_alt_l_collapses`, `more_and_less_take_turns_in_the_same_cell`, `the_wheel_over_a_folded_history_is_the_chats`) have the same exposure, with shorter windows.

## Fix 1: a clock the drawer's merges read, pinnable in tests

This changes a little non-test code, so production behavior stays the same:

- `app/ticks.rs`: add a field `clock: Option<i64>` to `Ticks`, holding the Unix seconds a test pinned. It defaults to `None`.
- `app/session.rs`, next to `animation_frame` and `set_animation_frame`, add two methods:
  - `pub(crate) fn unix_now(&self) -> i64` returns the pinned clock, or `chrono::Utc::now().timestamp()` when none is pinned.
  - `#[cfg(test)] pub(crate) const fn pin_clock(&mut self, secs: i64)` pins it, documented as a fixed clock for tests, like `set_animation_frame`.
- `renderer/todo_drawer/rows.rs` `entry_lines`: use `app.unix_now()` in place of `chrono::Utc::now().timestamp()`.

The tests in `renderer/tests/todo_drawer_merges.rs` then use one instant:

- `drawer_queue` takes `now: i64` instead of reading the clock.
- `drawer_app()` reads the clock once, pins the app to it with `pin_clock(now)`, and builds the queue from it. This keeps `just_now()` landings inside the 24-hour history window, which still uses the real clock.
- `test_a_members_chat_lists_the_merges_it_pushed` pins and passes `now` the same way.
- `test_a_silent_run_and_a_parked_merge_say_why` takes `now` from `app.unix_now()` and sets `heard = now - 12 * 60`.

The hover tests keep checking exactly what they check today, every frame against every other, now with no clock moving underneath. `~14 min`, `4m` and `no word for 12 min` become exact for the whole test.

## Fix 2: draw the drawer tests' screens past the FILES loading delay

`rows_of` in `renderer/todo_drawer/tests.rs` is the one draw helper behind `rows`, `tall`, `edges` and `scroll_to_end`. Before drawing, it calls `app.backdate_files_wait(crate::app::run_log::LOADING_DELAY)`. This test hook already exists (`app/tests/files_tree.rs` and `renderer/sandbox.rs` use it). Every frame then shows the FILES tab in its settled `Loading files…` state from the first frame on, so a whole-screen comparison sees only what the test changed. A comment there says why. None of the drawer helpers match that text (`header`, `row_with` needles such as `active`, ` more`, `│ +  `), so no assertion changes. `maximize.rs` has its own `screen` helper; I will check whether it compares whole frames across time and route it through `rows_of` or add the same call if so.

## Coordination

COO2 asked me to warn RUS442 before touching drawer code, but RUS442 is not reachable now (send_to_agent lists only AGE1325, RUS443, RUS445, RUS449, RUS452, RUS453). The non-test change is one line in `renderer/todo_drawer/rows.rs` plus a getter, a field and a test hook. RUS442's hover-shift work is in the desktop to-do queue, so a clash is unlikely. I will mention this in the report. RUS452's and RUS453's tests are not touched.

## Verification

- Before and after the fix, run the crate's test binary (`cargo test -p aura-ui-terminal --lib`) in loops: `todo_drawer_hover` alone 300 times, and the full crate three at a time for 30 rounds, checking that neither test ever fails. Before the fix that load failed 42 times in 90 runs.
- `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`.
- `bash scripts/check_file_size.sh`, since `tests.rs` is at 477 lines and must stay under 500.
- Add a changelog entry at `repos/aura-harness/changelog.d/flaky-to-do-drawer-tests-rus454.md` under `##### Fixed`, then `git_ship`.
