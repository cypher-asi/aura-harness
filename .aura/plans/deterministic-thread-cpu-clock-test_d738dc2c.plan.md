---
name: Deterministic thread CPU clock test
overview: Make `this_thread_is_seen_on_a_cpu_and_its_clock_moves` wait for the thread's own CPU time instead of wall time, so parallel load can no longer starve it into a false failure, while still checking that the thread is on a CPU and its clock advances.
created_at: 2026-12-05T04:55:41Z
author: 455c3bdedecb1b30b20ea7e082eeb6477312e8192b62e0e62a06dbef3d470bc1
model: claude/claude-opus-5-5
machine: aura-rus453-455c
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: fix-test
  content: Rewrite the test in cpus.rs to spin until the CPU clock advances 1 ms, capped at 30 s, reporting ran/waited
  status: pending
- id: verify
  content: Run the test alone, repeated full aura-app runs, and runs under simulated CPU load
  status: pending
- id: lint
  content: Run cargo fmt check and clippy for aura-app
  status: pending
- id: ship
  content: Add changelog.d entry and git_ship
  status: pending
---

# Deterministic thread CPU clock test

Make `this_thread_is_seen_on_a_cpu_and_its_clock_moves` wait for the thread's own CPU time instead of wall time, so parallel load can no longer starve it into a false failure, while still checking that the thread is on a CPU and its clock advances.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Rewrite the test in cpus.rs to spin until the CPU clock advances 1 ms, capped at 30 s, reporting ran/waited
- [ ] Run the test alone, repeated full aura-app runs, and runs under simulated CPU load
- [ ] Run cargo fmt check and clippy for aura-app
- [ ] Add changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## Why it fails under load

The test lives in `repos/aura-harness/crates/surface/aura-app/src/event_loop/tests/load/cpus.rs`. It reads the thread's scheduler clock from `/proc/thread-self/schedstat`, spins for **5 ms of wall time** (`Instant::now()`), then asserts the thread **ran on a CPU for at least 1 ms**. Those are two different clocks. In a full parallel `cargo test -p aura-app` run, about 1,575 tests compete for the cores. If the thread is preempted for more than 4 ms of that 5 ms window, it gets less than 1 ms of CPU time and the assertion fails. That time goes into the schedstat `waited` field, which the test never reports. The kernel adds to `sum_exec_runtime` only at scheduler ticks and context switches (every 4 ms at HZ=250), so the measured run time also comes in coarse steps. That makes a short window more fragile still.

The code under test is correct. `ThreadClock::now` parses fields 1 and 2 of schedstat, and `this_cpu` reads field 39 of stat (index 36 after the closing parenthesis of the command name). Only the test is wrong: it assumes a fixed wall-time window buys a fixed amount of CPU time.

## The fix

Keep spinning until the thread's own CPU clock has advanced at least 1 ms, re-reading `ThreadClock::now()` as it goes, instead of stopping after fixed wall time. Under any load the thread eventually gets its CPU time, so the test passes once the scheduler has really counted the work. That is exactly the property the test checks.

- A generous wall-time cap (30 s) keeps a real regression from hanging the run. If the clock never moves (for example, if schedstat stopped updating), the test still fails with a clear message. The message includes `ran`, `waited` and the spin count, so a failure says whether the thread was starved or the clock is stuck.
- Re-read the clock every few thousand spins, not on every iteration, so most of the time goes to computing rather than to `/proc` reads.
- Keep the existing early return when the kernel has no schedstat, and keep the `this_cpu()` check (`cpu < 4096`) unchanged.
- Extract a small `spin_until_ran(before, at_least, cap) -> (ThreadClock, u64)` helper next to the test, inside the test, so the test stays short and readable. No production code changes.

## Verifying it

- Run the test alone, then repeat the full `cargo test -p aura-app` about 5 times in a row to confirm it passes every time.
- Simulate CPU load: start one busy loop per core and a few extra (for example, `nproc`+4 copies of `sh -c 'while :; do :; done'`), pin the test to one busy CPU with `taskset -c 0`, and run the test 20 times. Run the full crate once under the same load as well. Afterwards, check that the old version fails under this load, if it reproduces, to show the fix is what made the difference.
- Run `cargo fmt --all -- --check` and `cargo clippy -p aura-app --all-targets -- -D warnings`.

## Shipping

Start a branch with `git_start_task`, add `repos/aura-harness/changelog.d/<branch-suffix>.md` with one line about the flaky test fix, and ship through the merge queue with `git_ship`.
