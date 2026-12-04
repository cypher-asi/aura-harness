---
name: Live progress in the merge queue view
overview: 'Record the step each running merge-queue entry is on (merging, building, tests, Postgres live tests, landing) and estimate run and wait times from recent landings. The QUEUE tab will show the running entry''s step, elapsed time and a progress bar, plus each waiting entry''s place in line and a rough wait, all updating live. It also fixes a gap: with the cloud runner on, the hub never showed the entry under test as running.'
created_at: 2026-12-03T07:05:25Z
author: 2bbaaf339b9ccb00c9fb3e334af577761f47a88fa0996a58a441d088dc371c3c
model: claude/claude-opus-5-5
machine: aura-rus276-2bba
todos:
- id: start
  content: git_start_task live-progress-in-the-merge-queue-view
  status: pending
- id: stage-types
  content: Add progress.rs (Stage, StageMark, StageTime, marker parsing) and MergeEntry stage/stages fields; fix literals
  status: pending
- id: state-stage
  content: Add QueueState::mark_stage and clear/close stages in start, finish, recover, release, import
  status: pending
- id: integrator-marks
  content: Integrator::stages(), GitIntegrator watch sender, marks in fetch/check/land/merge_pr; split integrate.rs into merging.rs
  status: pending
- id: log-follower
  content: 'Follow check log for queue-check: stage markers; emit postgres marker in .aura/queue-check.sh'
  status: pending
- id: processor-marks
  content: Processor::marking_stages wrapping run_one and run_batch, persisting and announcing stages
  status: pending
- id: run-times
  content: RunTimes::of_recent estimate from recent landings with tests
  status: pending
- id: mirror-overlay
  content: Mirrored runner runs overlay on MergeQueue::page, forget on stop; queue_status step fields
  status: pending
- id: ui-view
  content: aura-ui view fields and merge_progress math with tests
  status: pending
- id: app-view
  content: 'aura-app live_view: estimate, step, position in queue_view with tests'
  status: pending
- id: terminal
  content: 'QUEUE rows and detail: step, bar, time left, position and wait; 5 s due; renderer tests'
  status: pending
- id: docs
  content: Docs (software-factory.md §5, merge-queue-runner.md §4) and changelog fragment
  status: pending
- id: verify-ship
  content: fmt, clippy, tests, file-size check; git_ship
  status: pending
---

# Live progress in the merge queue view

Record the step each running merge-queue entry is on (merging, building, tests, Postgres live tests, landing) and estimate run and wait times from recent landings. The QUEUE tab will show the running entry's step, elapsed time and a progress bar, plus each waiting entry's place in line and a rough wait, all updating live. It also fixes a gap: with the cloud runner on, the hub never showed the entry under test as running.

## Todos

- [ ] git_start_task live-progress-in-the-merge-queue-view
- [ ] Add progress.rs (Stage, StageMark, StageTime, marker parsing) and MergeEntry stage/stages fields; fix literals
- [ ] Add QueueState::mark_stage and clear/close stages in start, finish, recover, release, import
- [ ] Integrator::stages(), GitIntegrator watch sender, marks in fetch/check/land/merge_pr; split integrate.rs into merging.rs
- [ ] Follow check log for queue-check: stage markers; emit postgres marker in .aura/queue-check.sh
- [ ] Processor::marking_stages wrapping run_one and run_batch, persisting and announcing stages
- [ ] RunTimes::of_recent estimate from recent landings with tests
- [ ] Mirrored runner runs overlay on MergeQueue::page, forget on stop; queue_status step fields
- [ ] aura-ui view fields and merge_progress math with tests
- [ ] aura-app live_view: estimate, step, position in queue_view with tests
- [ ] QUEUE rows and detail: step, bar, time left, position and wait; 5 s due; renderer tests
- [ ] Docs (software-factory.md §5, merge-queue-runner.md §4) and changelog fragment
- [ ] fmt, clippy, tests, file-size check; git_ship

<!-- end of generated header: edit below -->

## What already exists

I checked `origin/main`, all 24 `aura/*` branches on origin and the PR list. No unlanded branch or PR does queue-progress or queue-status work. Every branch ahead of main is Postgres-copy, panel-border or fix work, and there are no open PRs. PRs #415 and #416 ("plan row progress") cover the plan row, not the queue. Main already has these pieces, and this work reuses them:

- The coordinator's `queue_status` (`aura-app/src/event_loop/coordinator_view/queue.rs`) reports `testing_since` and `testing_minutes`.
- `MergeEntryView` has `started_at`. The QUEUE row's third line says `testing · 2 min`, and the tab redraws when that text would change (`aura-ui-terminal/src/renderer/channel_queue/timing.rs`, through `due`).
- Entries keep `started_at` and `finished_at` in the queue file and in `merge-history.jsonl`, so recent run times can be measured without new data.

**A gap found while reading.** With the cloud runner on (the default for this repo), the hub's `RunnerLink::poll` mirrors the runner's queue through `QueueState::import`. Its `takes_over` never accepts an incoming `Running` record. So the hub's copy, and with it the QUEUE tab and `queue_status`, shows the runner's entry under test as **queued**. Writing `Running` into the hub's file would be wrong: recovery, `hand_back` and `queue_busy` all treat it as the hub's own run. The fix is an in-memory overlay (Phase 3).

Two pieces are missing: the step-by-step stage, and a time estimate.

## Phase 1: Record the stage in the merge queue crate

All in `crates/exec/aura-exec-merge-queue`.

- Add a new module `src/progress.rs` with:
  - `Stage`: `Merging`, `Building`, `Testing`, `Postgres`, `Landing`, serialized in snake_case. Each has a `key()`, a `label(target)` ("merging with main", "building", "running tests", "Postgres live tests", "landing on main") and a default duration.
  - `StageMark { stage, since }` and `StageTime { stage, secs }`.
  - `STAGE_PREFIX = "queue-check: stage:"` and `stage_in_line(line) -> Option<Stage>`.
  - Export them from `lib.rs`.
- Add two fields to `MergeEntry` in `entry.rs`, both `#[serde(default, skip_serializing_if = ...)]` so old files and old peers still read:
  - `stage: Option<StageMark>`, the step it is on now.
  - `stages: Vec<StageTime>`, how long each step of its last run took, summed per stage in first-seen order.
  - Update every struct literal the compiler flags (`state.rs` `new_entry`, `scan/tests.rs`, `history/tests.rs`, `entry.rs` test, `tests/it/overlap.rs`, `aura-app` `factory/conflicts.rs` and `notes.rs` tests), and extend the round-trip test.
- Add a new module `src/state/stage.rs`. `QueueState::mark_stage(stage, now) -> bool` moves every running entry to `stage`, adding the time of the step it leaves to `stages`. A private `close_stage(entry, now)` ends the current step.
- Hook the stage into the entry's life in `state.rs`:
  - `start()` clears both fields, so a fresh run starts fresh.
  - `finish()` closes the step for merged or failed entries, and clears both for a hold.
  - `recover()`, `release()` (`state/batch.rs`) and an imported running entry queued again (`state/import.rs`) clear both.
- Have the integrator report steps:
  - Add `fn stages(&self) -> Option<tokio::sync::watch::Receiver<Option<Stage>>>` to the `Integrator` trait, defaulting to `None`, so test fakes are untouched.
  - `GitIntegrator` holds a `watch::Sender` (`watch::channel(None).0`, written with `send_replace`). `new` stops being `const`.
  - It marks `Merging` at the start of `fetch` and `fetch_batch`, `Building` or `Testing` per check in `check()` (extract a helper so the loop stays under 50 lines), and `Landing` at the start of `land()` and `merge_pr`.
- Keep `integrate.rs` (498 lines) under 500 by moving `merge`, `merge_commit` and `settle` into a new `integrate/merging.rs`.
- Let checks name their own steps:
  - A new `integrate/stages.rs` follows the check log while `run_check_on` runs. It reads new complete lines every second from a saved offset, starting again at 0 if the file was recreated. For each `queue-check: stage: <key>` line it marks that stage.
  - `checking.rs` wraps the check in this follower.
- Persist steps as they come:
  - A new `processor/stages.rs` adds `Processor::marking_stages(work)`. It runs the integrate future in a `biased` `select!` loop alongside `stages.changed()`. It ignores the value already there at the start, saves each new stage with `mark_stage`, and announces `QueueEvent::Changed`. A save error is logged, never fatal.
  - `run_one` (`processor.rs`) and `run_batch` (`processor/batch.rs`) wrap their integrate calls in it, inside the existing timeout.
- In `.aura/queue-check.sh`, in the aura-db block of the test check, print `queue-check: stage: postgres` before aura-db's tests, only when `AURA_DB_TEST_URL` is set (Postgres came up). Document the marker in the script's header.

## Phase 2: Estimate from recent runs

Add a new module `src/progress/times.rs` (make `progress` a folder) with `RunTimes::of_recent(entries)`. It is pure and unit-tested.

- It measures the 20 newest landed entries that have both `started_at` and `finished_at`. `samples` is that count, and `run_secs` is the median of their durations.
- If some of them recorded `stages`, each stage gets two numbers: `secs`, the median over the runs that had that stage, and `share_permille`, how often it occurs. For example, Postgres appears only when aura-db is touched.
- If none of them recorded stages (history from before this change), the default durations are scaled so their sum matches `run_secs`.
- If there are no samples at all, the defaults are used as they are: merging 30 s, building 4 min, testing 5 min, Postgres 2 min at share 0, landing 30 s.

## Phase 3: Show the runner's running entry on the hub

- Add a `mirrored_runs` field to `MergeQueue`: a `std::sync::Mutex` holding the time of the last mirror and the runner's `Running` entries.
  - `mirror()` (`processor/import.rs`) replaces it on every poll, and announces `Changed` when the set of branch, head and stage differs. That way a stage change on the runner reaches the tab within one 15 s poll.
  - A new `MergeQueue::forget_mirrored_runs()` clears it. `RunnerLink::stop` calls it after its final mirror.
- `page()` overlays these entries in a new `page::with_mirrored_runs`, unless they are older than 5 minutes. A local entry that is still `Queued`, with the same branch and head, takes the runner's record (status, `started_at`, attempts, stage, stages, detail) under its own id.
  - Only `page()` changes. `entries()`, the queue file, recovery, `hand_back` and `queue_busy` never see the overlay.
- `queue_status` gains `step` and `step_since` for a running entry. Because it reads `page()`, it now reports `testing_since` with the runner on too.

## Phase 4: The view

- In `aura-ui` (`events/views/merge_queue.rs`, with the math in a new `events/views/merge_progress.rs`, exported from `events/mod.rs`):
  - `MergeEntryView` gains `step: Option<MergeStepView { key, label, since }>` and `position: Option<u32>`.
  - `MergeQueueView` gains `estimate: Option<RunEstimateView { steps: Vec<StepEstimateView { key, secs, expected_secs }>, run_secs, samples }>`.
  - All new fields are serde-defaulted. The struct literals the compiler flags get the new fields or `..Default::default()`.
- The pure functions take seconds, since `aura-ui` has no chrono:
  - `RunEstimateView::progress(step_key, run_elapsed, step_elapsed) -> RunProgress { fraction, left_secs }`. Time left is what remains of the current step's `secs` (never below the larger of 15 s and a tenth of the step), plus the `expected_secs` of every later step. The fraction is elapsed divided by (elapsed plus left), held below 0.99 while running. An unknown step falls back to `run_secs` minus elapsed.
  - `wait_secs(position, running_left)` is what the running entry has left plus (position − 1) × `run_secs`.
  - `is_measured()` is true when `samples >= 3`.
- In `aura-app`, a new `event_loop/factory/live_view.rs` used by `factory/view.rs::queue_view`:
  - It builds the estimate view from `RunTimes::of_recent(entries)`, where the entries are the page, which holds up to 100 finished merges.
  - It sets `step` only for running entries, with the label using the target's name.
  - It numbers `position` 1, 2, 3… over queued, unparked entries, oldest first, which is the claim order.

## Phase 5: The QUEUE tab, terminal and desktop

The desktop draws these same rows, so one renderer change covers both.

- A new `renderer/channel_queue/progress.rs` holds the pure text and bar builders, with unit tests. Bar glyphs are `█` and `░` as in the boot bar, 10 cells, muted, nothing coloured but the dots. Durations read `under a minute`, `N min`, `H h M min`.
- The running row changes like this:
  - Row 3 becomes `running tests · 4 min`. A batch reads `batch of 3 · building · 4 min`.
  - Row 4 becomes `█████░░░░░ 45% · ~5 min left · PR #244`. The PR link's column moves by the prefix's width, which needs `underline_start` turned into a ranged underline in `rows.rs`.
  - `~N min left` appears only when the estimate is measured.
- The queued row's third line reads `#2 in line · ~12 min wait · queued 3 minutes ago`. The first in line with nothing running reads `next`. The wait is left out when the estimate isn't measured, or while the queue is held by hand or the target is broken. A parked entry is unchanged.
- The detail view (`detail.rs`) gains `Step`, `Progress` and `In line` facts.
- Live updates:
  - Stage changes arrive through `QueueEvent::Changed`, which reaches `publish`. With the runner on, they arrive with its poll.
  - Elapsed time, the bar and the waits move between updates because rows return a `due` of at most 5 s while a running entry shows progress.
  - A view without `step`, `position` or `estimate` renders exactly as today, so existing snapshots hold.

## Tests

- Stage parsing:
  - `stage_in_line`, table-driven.
  - Follower offsets: lines split across reads, and a recreated file.
- `mark_stage`, start, finish, hold and recover in `state/stage.rs`.
- `marking_stages`: a fake integrator marks `Building`, then waits on a `Notify`. While it runs, the queue file shows `Building`. After it finishes, `stages` holds both steps.
- `tests/it/stages.rs`: a real repo whose test check prints the Postgres marker and sleeps 2 s. The integrator's receiver sees `Merging`, `Testing`, `Postgres` and `Landing`, in order.
- `RunTimes`:
  - With no history, the defaults are used.
  - The median of landed runs; failed runs are ignored.
  - Per-stage medians and Postgres's share.
  - Old history without stages scales the defaults.
- Mirror overlay:
  - `page()` shows the runner's entry running with its stage, while `entries()` keeps it queued.
  - A stage change announces `Changed`.
  - `forget_mirrored_runs` clears the overlay.
- `aura-ui` progress math:
  - Mid-step progress.
  - An overrun stays under 100% and keeps time left at or above the floor.
  - An unknown step.
  - Waits by position.
- `aura-app` `live_view`: positions skip parked and running entries, a step is shown only while running, and the estimate is built from the page.
- Terminal:
  - `progress.rs` unit tests.
  - A new `renderer/tests/channel_queue_progress.rs`, registered in the tests module: a running entry shows its step, bar and time left, and queued entries show `#1`/`#2` and their wait.
- Checks: run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test` for `aura-exec-merge-queue`, `aura-ui`, `aura-ui-terminal`, `aura-app` and `aura-desktop`. Then run `bash scripts/check_file_size.sh`.

## Decisions

- **Stage source.** The integrator marks the steps it knows itself. A check can name a finer step with a `queue-check: stage: <key>` line, and only known keys count. Only the Postgres step uses this today.
- **Monotonic Postgres step.** The script marks Postgres only before aura-db's own tests, so the step order never goes backwards. Postgres starting up earlier counts as running tests.
- **Estimate.** It uses the median of the 20 newest landings, per step when steps were recorded. Before 3 landings are measured, the bar runs on default durations, and no "~N min left" or wait is shown.
- **Rough wait.** It is the running entry's time left plus one typical run per entry ahead. Batching and failures are not modelled.
- **Runner's running entry.** It is shown through an in-memory overlay on `page()`, never written to the hub's file, and dropped after 5 minutes without a poll.
- **No GitHub polling.** Progress comes only from the queue itself.
- The design goes in a new "Live progress" subsection of §5 of `docs/software-factory.md`, and in a paragraph on the overlay in `repos/aura-harness/docs/merge-queue-runner.md` §4. The changelog entry goes in `repos/aura-harness/changelog.d/live-progress-in-the-merge-queue-view-rus276.md`.
