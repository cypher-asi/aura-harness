---
name: 'Merge queue: silence cutoff for checks and a live feed for cargo test'
overview: Nothing hung in r110. The runner tests with plain `cargo test`, which the live feed can't read, so a working run looked silent. A real hang in a build or test was only cut off at the 60 minute check limit. This adds a 10 minute silence cutoff for checks (a silent batch gets split and its entries retried alone) and makes the feed understand libtest output.
created_at: 2026-12-06T03:38:41Z
author: 782473a4b4e9a5b0e0a5c00e21767813afb148f78c45d447131b370e07186b17
model: claude/claude-opus-5-5
machine: aura-rus566-7824
todos:
- id: silence
  content: Split checks.rs into a module and add CheckLimits with a silence watch in run_check_on, plus unit tests
  status: pending
- id: config
  content: Add check_silence_secs to QueueConfig and pass check_limits() at every run_check_on call (queue and aura-exec-tools preship)
  status: pending
- id: repo-config
  content: Set check_silence_secs = 600 and check_timeout_secs = 2400 in .aura/merge-queue.toml
  status: pending
- id: libtest-feed
  content: Teach the LogTail parser libtest's Running, test and test result lines, with tests
  status: pending
- id: it-test
  content: 'Integration test: a silent batch is split and the silent entry fails alone'
  status: pending
- id: docs
  content: Update merge-queue-runner.md and add the changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy, the crate tests and the size check, confirm rus543@4d7d08ec passes the goldens, then git_ship
  status: pending
---

# Merge queue: silence cutoff for checks and a live feed for cargo test

Nothing hung in r110. The runner tests with plain `cargo test`, which the live feed can't read, so a working run looked silent. A real hang in a build or test was only cut off at the 60 minute check limit. This adds a 10 minute silence cutoff for checks (a silent batch gets split and its entries retried alone) and makes the feed understand libtest output.

## Todos

- [ ] Split checks.rs into a module and add CheckLimits with a silence watch in run_check_on, plus unit tests
- [ ] Add check_silence_secs to QueueConfig and pass check_limits() at every run_check_on call (queue and aura-exec-tools preship)
- [ ] Set check_silence_secs = 600 and check_timeout_secs = 2400 in .aura/merge-queue.toml
- [ ] Teach the LogTail parser libtest's Running, test and test result lines, with tests
- [ ] Integration test: a silent batch is split and the silent entry fails alone
- [ ] Update merge-queue-runner.md and add the changelog fragment
- [ ] Run fmt, clippy, the crate tests and the size check, confirm rus543@4d7d08ec passes the goldens, then git_ship

<!-- end of generated header: edit below -->

## What happened to r110

Nothing hung. r110 (q1245 to q1248) ran 12 minutes: build 201 s, test 508 s. It failed on 9 aura-ui-terminal goldens and is now being split. I checked this locally with `cargo test -p aura-ui-terminal --lib`:

- main plus q1245, q1247 and q1248 (rus542, rus553, rus551) passes all 9 goldens.
- main plus RUS543's `aura/channel-chat-todo-insets-rus543` at `7000df26`, its head before 03:22, fails exactly those 9, with the banner drawn further left. Its code moves the chat's insets, but main's new channel goldens were still recorded at the old insets.
- RUS543's next commit, `4d7d08ec` ("Re-record main's new channel goldens at the to-do drawer's insets"), re-records exactly those 9 files.

So the culprit is RUS543's entry (q1246 in the batch), not the runner's environment and not a stale golden on main. Bisection will fail that entry alone, and the other three land. Its re-ship at `4d7d08ec` should pass. I'm still confirming that locally, and the result goes in the report. The queue unblocks itself, so nothing needs to change on the queue by hand.

## Why the feed had no lines or test count

The runner has no `cargo-nextest`. The failure output on PR 718 is libtest's (`---- name stdout ----`), and this snapshot's `~/.cargo/bin` has no nextest either. So `.aura/queue-check.sh` falls back to `cargo test`.

`LogTail`'s parser (`src/live/log_tail.rs`) only understands nextest's `Starting N tests` and `PASS`/`FAIL` lines. After the script's first `harness: testing` line, the whole 8.5 minute test step sent no line, no status and no count. The hub's `heard` time stopped moving, and the run read as stuck after 10 minutes. That flag only affects the display; it cuts nothing off.

## What cut-off exists today

- `Limits::stall` (30 min) skips the build and test steps on purpose.
- The only limit on a check is `check_timeout`, which defaults to 60 minutes. `.aura/merge-queue.toml` doesn't set it.
- `entry_timeout` is 3 hours.

So a check that really hangs holds the queue for up to an hour. A timed-out batch check already goes through bisection (`BatchOutcome::Failed`, then `planner.failed`), and a timed-out single check fails its entry once without a rerun. That path is correct; only the time limit is too long.

## Change 1: cut off a check that prints nothing

Split `crates/exec/aura-exec-merge-queue/src/checks.rs` into `checks/mod.rs`, `checks/silence.rs` and `checks/tests.rs`, to stay under 500 lines.

- Add `pub struct CheckLimits { pub total: Duration, pub silence: Duration }`. Add `From<Duration>` (total, with silence at `DEFAULT_CHECK_SILENCE` = 10 min) so `run_check_on` takes `impl Into<CheckLimits>` and existing callers barely change.
- In `run_check_on`, race `child.wait()` under `total` against a silence watch. The watch polls the log file's length about every `silence / 10`, bounded to 10 ms to 5 s, and fires once the length hasn't changed for `silence`.
- When the watch fires, drop the `GroupGuard`, kill the shell, and return `CheckFailure { timed_out: true, exited: false }`. The reason reads `check printed nothing for 10 min; its processes were killed. Its output ended:` followed by the log's tail.
- Because it is `timed_out`, the existing paths apply: a batch is split and its entries retried in smaller groups, down to one. An entry on its own fails once, with no diagnosis rerun.

Ten minutes is safe next to normal output. Cargo prints `Compiling` per crate, libtest prints a line per test plus `has been running for over 60 seconds`, and Postgres has at most 180 s to start.

## Change 2: config and callers

- In `src/config.rs`, add the `check_silence_secs` key. That means `ConfigFile`, `KNOWN_KEYS`, a `QueueConfig::check_silence` field (default `DEFAULT_CHECK_SILENCE`), `QueueConfig::check_limits()`, and the module doc's TOML example. Move the inline tests to `config/tests.rs` if the file would pass 500 lines.
- Pass `config.check_limits()` in `integrate/checking.rs`, `integrate/pipeline.rs`, `integrate/diagnose.rs` (both calls), `integrate/trouble/settle.rs` (both calls) and `runner/preship/run.rs`. Its `left` becomes the total and keeps the default silence.
- `crates/exec/aura-exec-tools/src/git_tool/preship.rs` gets the default silence through `limit.into()`.
- In `.aura/merge-queue.toml`, set `check_silence_secs = 600` and tighten `check_timeout_secs = 2400`. That leaves room for a cold full build after a runner is replaced, and ends an hour-long hold.

## Change 3: the live feed reads cargo test

In `src/live/log_tail.rs`, `Parser::test_line` learns libtest's lines:

- `Running unittests src/lib.rs (target/debug/deps/aura_ui_terminal-…)` sets the binary being tested.
- `test <name> ... ok|ignored|FAILED` counts a test run. A `FAILED` result becomes a red `FAILED: <name>` line.
- `test result: FAILED. …` becomes a red line.
- The status reads `testing aura_ui_terminal: 812 tests run`, sent at most once per `EVERY`. Status events update the hub's `heard`, so a working `cargo test` run is never flagged stuck again.

Libtest doesn't print a total up front. Its count therefore goes in the status rather than a `Tests(done, total)` event, so the progress bar isn't skewed by a total that keeps growing. Nextest's handling doesn't change.

## Tests

- `checks/tests.rs`:
  - A silent check (`echo start; sleep 5`, silence 300 ms) is cut off with `timed_out` and the new reason.
  - A check printing every 100 ms for longer than the silence passes.
  - A silence cut-off kills the check's children too.
- `tests/it/check_timeout.rs`:
  - A batch of two (`batch: 2`, `check_silence: 1 s`) where one entry's test goes silent. The batch is split, the good entry lands alone, and the silent one fails alone, once, with "printed nothing".
- `src/live/log_tail/tests.rs`:
  - A libtest log gives the binary status, the running count, one red line per `FAILED` test and the red `test result: FAILED.` line.
- `config.rs` tests: `check_silence_secs` is read, and its default applies.

## Docs and changelog

- In `docs/merge-queue-runner.md`, under "Live feed and progress", note that libtest lines are read too. In the failure table, add a row saying a build or test that prints nothing for `check_silence_secs` (10 min) is cut off and handled like a timeout: a batch is split, and an entry on its own fails once.
- Add `repos/aura-harness/changelog.d/merge-queue-batch-hung-in-test-step-rus566.md` with a `### ` title.

## Checks before shipping

Run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue -p aura-exec-tools --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and `bash scripts/check_file_size.sh`, all in `repos/aura-harness`.

## Follow-up outside this change

Installing `cargo-nextest` on the runner's snapshot would give per-test timeouts and the progress bar's test count. That is a change to the runner image, so I'll recommend it to COO2 rather than do it here.
