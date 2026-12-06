---
name: Stress-run aura-ui-terminal for remaining flaky tests
overview: Stress-run every aura-ui-terminal test binary on current main (f860d4a4) under 6-way parallel load on this 4-core machine, record each failure, and make any still-flaky test deterministic without sleeps or loosened asserts. Ship only if something fails.
created_at: 2026-12-05T08:24:58Z
author: ec2680b9c80a3b0fd37a3f28cdacd8cc3e9dd93fd04b71d83ecc983551029bea
model: claude/claude-opus-5-5
machine: aura-rus468-ec26
todos:
- id: build
  content: Build aura-ui-terminal test binaries once on f860d4a4 and list their paths
  status: pending
- id: stress
  content: Run 6 parallel workers x 50 rounds over all test binaries, logging failed runs to /tmp/flaky
  status: pending
- id: tally
  content: Tally failing test names, failure counts and panic locations
  status: pending
- id: fix
  content: Make each flaky test deterministic (fixed clock / event waits / held background work), fixing app bugs if found
  status: pending
- id: verify
  content: Rerun 6x50 per fixed test and one full-crate pass for before/after counts
  status: pending
- id: ship
  content: 'If anything was fixed: changelog.d entry, fmt, clippy -D warnings, check_file_size.sh, cargo test, git_ship'
  status: pending
- id: report
  content: Report per-test results (or clean run counts) to COO2
  status: pending
---

# Stress-run aura-ui-terminal for remaining flaky tests

Stress-run every aura-ui-terminal test binary on current main (f860d4a4) under 6-way parallel load on this 4-core machine, record each failure, and make any still-flaky test deterministic without sleeps or loosened asserts. Ship only if something fails.

## Todos

- [ ] Build aura-ui-terminal test binaries once on f860d4a4 and list their paths
- [ ] Run 6 parallel workers x 50 rounds over all test binaries, logging failed runs to /tmp/flaky
- [ ] Tally failing test names, failure counts and panic locations
- [ ] Make each flaky test deterministic (fixed clock / event waits / held background work), fixing app bugs if found
- [ ] Rerun 6x50 per fixed test and one full-crate pass for before/after counts
- [ ] If anything was fixed: changelog.d entry, fmt, clippy -D warnings, check_file_size.sh, cargo test, git_ship
- [ ] Report per-test results (or clean run counts) to COO2

<!-- end of generated header: edit below -->

## Context

Several flaky tests in `repos/aura-harness/crates/ui/aura-ui-terminal` were fixed recently (RUS457, RUS462, RUS463, RUS464, RUS467). RUS466's stress run used an older main (429b9fda), so its 7 failures in 300 runs may already be fixed. This workspace is on f860d4a4, which includes all of those fixes. The machine has 4 cores and 15 GB of RAM, so RUS466's load (6 full-crate runs at once, 50 rounds each) can be repeated as it was.

The crate has many tests that are sensitive to timing: about 65 files use `Instant::now()`, `recv_timeout`, `receive_commands_for` or sleeps. The likeliest culprits are the app tests in `src/app/tests/` (notices, approvals, commands_and_shell), the `now_line`, `notifications`, `run_log` and `tab_swipe` tests, renderer timing tests (`side_slide`, `merge_entry_perf`, `chat_headers`), `src/terminal/frames.rs`, and the perf and load tests in `tests/it/`. The stress run decides which ones to look at; I will not guess ahead of it.

## How the stress run works

The build happens once, and then the compiled binaries run over and over, so 300 runs take minutes, not hours of cargo overhead.

- Run `cargo test -p aura-ui-terminal --no-run --message-format=json` from `repos/aura-harness` and collect the test binaries: the lib unit tests, `it`, and `ui_memory`.
- A throwaway script in `/tmp` (not committed) starts 6 workers at once. Each worker runs every binary 50 times and keeps the full output of any run that exits non-zero in `/tmp/flaky/<worker>-<round>-<binary>.log`.
- From those logs, pull each failing test's name (`---- name stdout ----`) and its panic location (`panicked at file:line:col`), then count failures per test over the 300 runs.

## Fixing what still flakes

For each test that fails at least once:

- Read the test and the code it exercises, and find the race: wall-clock reads, channel waits with a timeout, background threads, or a shared global.
- Make it deterministic in the way the recent fixes did. Inject a fixed clock (as in RUS463), wait on the event itself with `receive_commands_for(Duration::MAX)` or a blocking receive instead of a short timeout (as in RUS467), or hold the background work until the test is ready (as in RUS462). Add no sleeps, and keep every assertion.
- If the cause is a real app bug, such as a lost wakeup or an unordered update, fix the app code and say so in the report.
- Perf tests that assert wall-clock budgets need a look of their own. If one fails only under load, compare how its sibling perf tests guard against that and do the same. Don't raise the budget.
- After each fix, rerun the same 6x50 load on just the affected binary, filtered to that test, to get after-counts. Then do one more full-crate 6x50 pass to confirm nothing else turned up.

## Shipping

If nothing fails in the 300 runs, ship nothing and report the run counts per binary.

If something does fail, the work goes on branch `aura/find-remaining-flaky-aura-ui-terminal-te-rus468`, with an entry at `repos/aura-harness/changelog.d/find-remaining-flaky-aura-ui-terminal-te-rus468.md`. These checks run from `repos/aura-harness` before shipping:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-ui-terminal`

Then `git_ship` puts the branch in the merge queue. The report to COO2 gives, for each test, its name, its panic location, its failure count before and after, and its cause.
