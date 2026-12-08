---
name: 'Deterministic terminal UI tests: FILES wait and member fade on the frame clock'
overview: Move the FILES tab's "Loading files…" wait from the system clock to the frame clock, and make the six listed tests draw on a held frame clock, so none of them depends on how fast the test thread runs. Measure the failure rate before and after under the same heavy load.
created_at: 2026-12-06T05:39:00Z
author: ba2f31cf0461495b5205c334e4b026c6c6ba9f977466524d60eb0868913560b9
model: claude/claude-fable-5-2
machine: aura-rus599-ba2f
todos:
- id: reproduce
  content: Build on main and measure the six tests' failure rates under load, keeping the failure output
  status: pending
- id: confirm-causes
  content: Confirm from the output that each failure is the FILES wait or the unfixed member fade; revise if not
  status: pending
- id: files-frame-clock
  content: Move the FILES wait in files_tree.rs to the frame clock, with the next-frame-time accessor in tab_swipe.rs
  status: pending
- id: hold-frame-time
  content: Add App::hold_frame_time and call it in the six tests' helpers
  status: pending
- id: unit-tests
  content: 'Add tests: FILES tab stays blank on a held clock and says loading once the frame clock passes the delay'
  status: pending
- id: measure-after
  content: Rerun 200 runs under the same load, plus whole-crate runs to spot other flaky tests
  status: pending
- id: checks
  content: Run the full tests for aura-ui-terminal and aura-desktop, fmt, clippy and the file-size check
  status: pending
- id: ship
  content: Write the changelog entry, ship through the merge queue and report to COO2
  status: pending
---

# Deterministic terminal UI tests: FILES wait and member fade on the frame clock

Move the FILES tab's "Loading files…" wait from the system clock to the frame clock, and make the six listed tests draw on a held frame clock, so none of them depends on how fast the test thread runs. Measure the failure rate before and after under the same heavy load.

## Todos

- [ ] Build on main and measure the six tests' failure rates under load, keeping the failure output
- [ ] Confirm from the output that each failure is the FILES wait or the unfixed member fade; revise if not
- [ ] Move the FILES wait in files_tree.rs to the frame clock, with the next-frame-time accessor in tab_swipe.rs
- [ ] Add App::hold_frame_time and call it in the six tests' helpers
- [ ] Add tests: FILES tab stays blank on a held clock and says loading once the frame clock passes the delay
- [ ] Rerun 200 runs under the same load, plus whole-crate runs to spot other flaky tests
- [ ] Run the full tests for aura-ui-terminal and aura-desktop, fmt, clippy and the file-size check
- [ ] Write the changelog entry, ship through the merge queue and report to COO2

<!-- end of generated header: edit below -->

## What the code reading points to

Nothing has been run yet: the crate is not built on this machine, so the causes below come from reading the code and are confirmed in the first build step, before any fix.

Five of the six listed tests draw a bare app two or more times and compare the frames whole, or against a golden recorded with a blank FILES tab. A bare app's FILES tab has no root, so it waits for its files. `App::files_empty_text` in `src/app/files_tree.rs` stamps `waiting_since` with `Instant::now()` on the first frame and `FilesTrees::waited_long` compares it with `since.elapsed()`. Once the real time between two frames of one test passes `LOADING_DELAY`, the later frame says "Loading files…" and the comparison fails. This is the cause RUS581 suspected, and it would explain `show_less_collapses_what_more_expanded_and_more_expands_again` (`collapsed == first`), `the_graph_at_each_zoom` (three goldens from one app), both panel border tests (borders on against borders off) and the `context_menu` `popups` tests (before, open and closed frames). Other tests already work around it one at a time with `backdate_files_wait` (`renderer/todo_drawer/tests.rs`, `renderer/sandbox.rs`) or `hold_loading_waits` (the desktop's tests).

`a_turn_to_the_task_fades_in_without_a_swipe` is different. The member rotation already runs on the frame clock (`member_worked` and `note_live` in `src/app/now_line.rs` use `frame_now`), but the test never fixes that clock. It ages the member to exactly two fade steps and draws again; the real time between its first and second frame is added on top, and under load that crosses into the third step. Here the production code looks right and the test is what draws on the real clock.

## Step 1: Reproduce before changing anything

Build the crate's tests on current main and run the six tests 200 times at 64 threads while six looping copies of the whole crate's tests load the 4 cores, as RUS581 measured. Keep the failure count per test and the failure output. Each failing screen should show "Loading files…" in the FILES tab, or the wrong fade colour for the member test. If a failure shows something else, that test gets its own cause found before going on, and the plan is revised.

## Step 2: The FILES wait on the frame clock

This is the production fix, in `src/app/files_tree.rs` with one small accessor in `src/app/tab_swipe.rs`. Neither file is in RUS581's change.

- `files_empty_text` takes its time from `self.frame_now()`: the wait starts at the time of the first frame drawn waiting, and is long once a later frame's time is `LOADING_DELAY` past it. `waited_long` takes `now` instead of calling `elapsed()`.
- `take_files_loading_due` runs on a tick, between frames, where `frame_now` is the last frame's time and would never come due on the system clock. It uses the time the next frame will be drawn at: the front end's clock when one is set, else the system clock. A new `pub(crate)` accessor on `App` next to `frame_now` returns that.
- `backdate_files_wait` starts from the same clock when no wait has begun, so the desktop test that calls it (`aura-desktop/src/shell/tests/frames.rs`) and `app/tests/files_tree.rs` keep working.

The desktop already sets the frame time on every refresh (`shell/refresh.rs`), so its FILES tab follows its own clock after this. Users see no difference: the message still appears after the same delay.

## Step 3: The listed tests draw on a held clock

Add `App::hold_frame_time`, a `#[doc(hidden)]` method in `src/app/tab_swipe.rs` that fixes the frame clock at the current time unless a test already set one. It is compiled in, not behind a feature, per the repo's rules. Then call it where each listed test builds its app or draws:

- `rows_in` in `renderer/queue_panel/tests/mod.rs`, which covers `show_less` and its sibling queue tests.
- `check` in `app/flow/tests/goldens.rs`.
- `rotating_app` in `renderer/tests/member_rotation.rs`.
- `screen` in `renderer/tests/panel_border_toggles.rs` and in `renderer/tests/panel_borders.rs`.
- `frame` in `app/context_menu/tests/popups.rs`.

With the clock held, a waiting FILES tab stays blank for every frame of a test, which is what the existing goldens show, so no golden is re-recorded. The member fade lands on exactly the step the test ages it to. No sleeps, retries or ignored tests are added.

The shared helpers in `renderer/tests/support.rs` are left alone on purpose: hundreds of tests draw through them, others are changing goldens in this crate now, and a crate-wide change of clock is a larger decision than this task.

## Step 4: Measure, check and ship

- Run the same load as step 1 on the fixed code: each listed test must pass 200 runs in a row. Report both rates side by side.
- Run the whole crate a few times under the same load and note any other test that fails. One with the same cause gets the same one-line hold; anything else is reported, not fixed here.
- Run `cargo test -p aura-ui-terminal -p aura-desktop --tests`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `bash scripts/check_file_size.sh` from `repos/aura-harness`.
- Write `repos/aura-harness/changelog.d/flaky-terminal-ui-tests-on-the-real-cloc-rus599.md` and ship with `git_ship`. If RUS581's branch has landed by then the merge is clean by file; the only shared idea is `frame_now`, which this change reads and does not alter.

## Decisions

- The tick's check for "due to say loading" uses the front end's clock when set, else the system clock, the same split RUS581 made for a notice letting go.
- The status row's swipe (`NowLines::advance` and `sliding` in `src/app/now_line.rs`) and the kept line's expiry still read the system clock while drawing. They are not behind any listed failure as far as the code shows, so they are left and named in the report, unless step 1 shows otherwise.
- The hold goes into the listed tests' own helpers rather than every test in the crate.

## What could go wrong

- Step 1 may show a second cause in one of the tests, for example something in the context menu frames besides the FILES tab. The failure output decides, and the fix follows the same rule: the frame clock in production code, a held clock in the test.
- A queue test that relies on real time passing between frames drawn through `rows_in` would change behaviour with the clock held. The full test run in step 4 catches that; such a test would set its own clock explicitly.
- 200 clean runs of a test that failed 2 in 200 before is weak evidence on its own. For those, the argument rests on the cause being removed, and the report will say so.
