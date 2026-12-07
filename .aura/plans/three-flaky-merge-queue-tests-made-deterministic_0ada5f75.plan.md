---
name: Three flaky merge queue tests made deterministic
overview: 'Fix a real stop bug that drops a finished landing before it is recorded, and remove two test races: a git process found before the kernel names it, and a fake `gh` that can hit "Text file busy". Then show 100 loaded runs pass and ship.'
created_at: 2026-12-06T05:19:52Z
author: cef917dbe5611b35b459eca7eb8049ae62a9a021c519f9c3f652d33cd6120857
model: claude/claude-opus-5-5
machine: aura-rus589-cef9
todos:
- id: start
  content: git_start_task for the flaky tests work
  status: pending
- id: recording-guard
  content: Add the recording flag, Recording guard and goes_on_after_stop in processor.rs and stop.rs
  status: pending
- id: guard-sites
  content: Take the guard after integrate in single.rs, batch.rs and tree.rs (run_round returns it)
  status: pending
- id: stop-tests
  content: Make stop tests wait on the cancel token; add a paused-time regression test for settle_for_stop
  status: pending
- id: stale-locks-test
  content: Handshake with git hash-object --stdin-paths before clearing in the stale_locks test
  status: pending
- id: gh-scripts
  content: Use write_executable in default_branch test and tests/it hook/askpass scripts
  status: pending
- id: checks
  content: fmt, clippy -D warnings, crate tests, file-size check
  status: pending
- id: stress
  content: 100 loaded runs of the lib binary (with RUS579's lock fix applied temporarily if not landed)
  status: pending
- id: ship
  content: Changelog entry, git_ship, report causes and fixes
  status: pending
---

# Three flaky merge queue tests made deterministic

Fix a real stop bug that drops a finished landing before it is recorded, and remove two test races: a git process found before the kernel names it, and a fake `gh` that can hit "Text file busy". Then show 100 loaded runs pass and ship.

## Todos

- [ ] git_start_task for the flaky tests work
- [ ] Add the recording flag, Recording guard and goes_on_after_stop in processor.rs and stop.rs
- [ ] Take the guard after integrate in single.rs, batch.rs and tree.rs (run_round returns it)
- [ ] Make stop tests wait on the cancel token; add a paused-time regression test for settle_for_stop
- [ ] Handshake with git hash-object --stdin-paths before clearing in the stale_locks test
- [ ] Use write_executable in default_branch test and tests/it hook/askpass scripts
- [ ] fmt, clippy -D warnings, crate tests, file-size check
- [ ] 100 loaded runs of the lib binary (with RUS579's lock fix applied temporarily if not landed)
- [ ] Changelog entry, git_ship, report causes and fixes

<!-- end of generated header: edit below -->

## What I found

I ran the lib test binary of `aura-exec-merge-queue` 150 times on main, 16 threads, with 6 to 8 busy loops for CPU load. I read the failure messages and the code paths. All three tests fail for different reasons. One is a production bug. Two are test races.

The same runs also failed `lock::tests::one_holder_at_a_time_until_it_drops_the_lock`, `processor::tests::an_entry_that_crashes_every_time_fails_instead_of_looping` ("the lock is free"), `processor::stop::tests::a_run_aborted_without_a_clean_stop_still_counts` and `a_planned_stop_after_a_stop_for_trouble_is_uncharged_again` ("never got there"). These all come from a processor lock held by a forked child's copy of its descriptor. RUS579's queued branch `aura/flaky-merge-queue-lock-test-2-rus579` fixes that with `flock(LOCK_UN)` on drop, and it has not landed yet. I will not copy that fix. The 100-run gate needs it, so I verify with it applied (see the last section).

## 1. A landing under way at a stop is dropped before it is recorded (production bug)

`processor/stop.rs` `settle_for_stop` lets a step in git work (merge, landing) continue after a planned stop. Every 20 ms (`LOOK`) it checks the feed phase. The integrator calls `feed.end()` (phase `None`) before it returns its outcome (`integrate/run.rs` `report_end`). The processor then records the run and saves the queue state on blocking threads (`single.rs` `run_one`: `end_run`, then `change`). Under load those saves take more than 20 ms. The next check sees phase `None`, treats it as "no git work", and drops the step. The landing that was pushed is then put back as `Queued, 0` and never recorded. That is the test's failure (`left: (Queued, 0) right: (Merged, 1)`), and it breaks the module's own invariant: "a landing push under way is recorded rather than redone". The same thing happens if the stop arrives after the integrator ended but before the record was saved.

The fix: the processor marks the window between a run's integrator returning and its end being saved, and the stop lets that window finish.

- Add `recording: AtomicBool` to `Inner` in `processor.rs` and initialise it in `open`.
- In `stop.rs`, add a guard `Recording<'a>` and `MergeQueue::recording()`. The guard sets the flag and clears it on drop, so a dropped step clears it too. Add a private `goes_on_after_stop()` that returns `recording || in_git_work(phase)`. Use it for both checks in `settle_for_stop`. Document this in the module invariants. It is still bounded by `STOP_GRACE`.
- Take the guard right after the integrator returns in three places. In `single.rs` `run_one`, it covers `end_run` and the state change. In `batch.rs` `run_batch`, it covers `end_run` and `batch_landed`, `put_back` or `batch_held`. In `tree.rs`, `run_round` returns `(RoundOutcome, Recording<'_>)`, and `tree_step` keeps the guard until `round_ended` or `batch_held` saves. It drops the guard before the entries that run alone start, so a stop never carries into a new run.
- Tests in `processor/stop/tests.rs`:
  - `SlowLanding` and `MergesThenTests` wait on the stop's `CancellationToken` instead of sleeping 300 ms. The landing then always ends inside the grace. Add a helper `run_then_cancel(queue, ready, cancel)` and have `run_then_stop` call it.
  - New regression test using `settle_for_stop` directly with `#[tokio::test(start_paused = true)]` and a feed in `Stage::Land`. A step that ends the feed, takes `queue.recording()` and then waits several `LOOK`s must come back `Some`. The same must hold when the feed had already ended and the guard was held before the stop. This test fails without the fix because paused time makes the 20 ms check fire first.

## 2. A git found before the kernel names it "git" (test race)

`stale_locks::tests::a_git_at_work_in_the_repo_keeps_its_locks_until_it_ends` failed 6 times. The first `clear` returned `Cleared([...])` where the test expected `Busy { pid }`. `Command::spawn` returns once the child's exec has replaced its memory (vfork release, or the exec pipe closing). The kernel sets the new `comm` a little later in `begin_new_exec`. Under load the scan in `procs::live_git_in` reads `/proc/<pid>/comm` in that gap. It sees the parent thread's name, so the child doesn't count as git.

The production logic is right. A process still in exec hasn't started work and holds no lock. A lock it takes later fails the identity check in `remove_unchanged`. So I fix the test: it waits until git is really running. It runs `git hash-object --stdin-paths` with stdout piped, writes one absolute path, and reads the hash git prints (git flushes each line). Only then does it call `clear`. Then it closes stdin, waits for git, and clears again. No sleeps.

## 3. A fake `gh` written in-process can be "Text file busy" (test race)

`forge::gh::default_branch::tests::the_default_branch_is_set_with_one_api_patch` writes its fake `gh` with `std::fs::write` and runs it at once. A child another test thread forks in between keeps a copy of the write handle until it execs, and exec then fails with `ETXTBSY`. The repo has a helper for exactly this: `aura_core_types::test_support::write_executable` (already used in `forge/gh/tests.rs` and `tests/it/scan.rs`). The test switches to it. The same pattern also appears in the integration test binary (`tests/it/lease_push.rs` twice, `tests/it/push_auth.rs`, `tests/it/reproducible_landing.rs`), so those hook and askpass scripts switch to the helper too.

## Verification and shipping

- Run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and `bash scripts/check_file_size.sh` from `repos/aura-harness`.
- Stress run: 100 consecutive runs of the lib test binary with `--test-threads=16` and 8 busy loops. Busy loops are started from a script file and killed by pid, not with `pkill -f`. If RUS579's branch is on main by then, merge main first. Otherwise apply its diff temporarily (`git diff origin/main...origin/aura/flaky-merge-queue-lock-test-2-rus579 | git apply`), run, then `git apply -R` it so it is not shipped. Any other failure gets investigated before shipping.
- Add the changelog entry `repos/aura-harness/changelog.d/flaky-merge-queue-tests-three-more-rus589.md` under "Fixed", then `git_ship`.
