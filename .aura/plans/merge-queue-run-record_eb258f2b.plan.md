---
name: Merge queue run record
overview: Every merge queue run (single entry, batch, pipeline, tree round, each bisection round, and each run cut off by a stop, crash or stall) gets one JSON line in a bounded `merge-runs.jsonl` with its entries, base and merge commits, step times, outcome and attributed cause. The runner sends the newest runs on its page, the hub keeps a mirrored copy, and `queue_status` shows them as `recent_runs` with per-cause counts and minutes.
created_at: 2026-12-04T20:36:17Z
author: bcc7ccd18c14ebeb38c9d79c06a721aff400d1662ad81b9e8c1df2295580f08c
model: claude/claude-opus-5-5
machine: aura-rus399-bcc7
todos:
- id: runs-types
  content: Add src/runs/ types (RunRecord, RunKind, RunResult, RunCause, RunFacts) and lenient decode
  status: pending
- id: attribute
  content: Write runs/attribute.rs verdicts with table-driven tests
  status: pending
- id: store
  content: Write runs/store.rs bounded jsonl store with seq, trim, mirror and tests
  status: pending
- id: facts
  content: Integrator::take_facts; GitIntegrator notes base, merge and flaky tests
  status: pending
- id: planner-round
  content: Planner bisection round counter with tests
  status: pending
- id: processor
  content: Move run_one to processor/single.rs; record runs in single, batch, tree, stop and recovery
  status: pending
- id: runner-mirror
  content: RunnerPage.recent_runs, QueueRunner::page fill, RunnerLink::poll mirror
  status: pending
- id: it-tests
  content: 'Integration tests: run_record.rs, runner_runs.rs, planned stop record'
  status: pending
- id: queue-status
  content: 'aura-app: ChannelQueue runs, queue/runs.rs recent_runs and run_stats, runs arg, tests'
  status: pending
- id: docs
  content: Update reliability doc fix 4 status and reading guide; add changelog fragment
  status: pending
- id: verify-ship
  content: fmt, clippy, tests, file-size check, then git_ship
  status: pending
---

# Merge queue run record

Every merge queue run (single entry, batch, pipeline, tree round, each bisection round, and each run cut off by a stop, crash or stall) gets one JSON line in a bounded `merge-runs.jsonl` with its entries, base and merge commits, step times, outcome and attributed cause. The runner sends the newest runs on its page, the hub keeps a mirrored copy, and `queue_status` shows them as `recent_runs` with per-cause counts and minutes.

## Todos

- [ ] Add src/runs/ types (RunRecord, RunKind, RunResult, RunCause, RunFacts) and lenient decode
- [ ] Write runs/attribute.rs verdicts with table-driven tests
- [ ] Write runs/store.rs bounded jsonl store with seq, trim, mirror and tests
- [ ] Integrator::take_facts; GitIntegrator notes base, merge and flaky tests
- [ ] Planner bisection round counter with tests
- [ ] Move run_one to processor/single.rs; record runs in single, batch, tree, stop and recovery
- [ ] RunnerPage.recent_runs, QueueRunner::page fill, RunnerLink::poll mirror
- [ ] Integration tests: run_record.rs, runner_runs.rs, planned stop record
- [ ] aura-app: ChannelQueue runs, queue/runs.rs recent_runs and run_stats, runs arg, tests
- [ ] Update reliability doc fix 4 status and reading guide; add changelog fragment
- [ ] fmt, clippy, tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## Why and where

Ranked fix 4 in `docs/merge-queue-reliability.md` says the queue keeps no lasting record of batch failures, bisection rounds, restarts or run durations. Today a run's facts exist only for a moment: the processor (`processor.rs` `run_one`, `processor/batch.rs` `run_batch`, `processor/tree.rs` `tree_step`) knows the claimed entries, the outcome and the step marks it takes from the feed. The integrator knows the base commit, the merge commit and whether a failing test turned out flaky (`integrate/diagnose.rs`, which since #559 works for script checks). Nothing writes any of this down. All the work is in `aura-exec-merge-queue`, plus a small read path in `aura-app`. The node and the hub's node client already pass `RunnerPage` through serde unchanged, so they need no code.

I'm already on a fresh branch, `aura/merge-queue-run-record-rus399`, at `origin/main`, so I'll build on it and not call `git_start_task`.

## The record

There is a new module `src/runs/` (`mod.rs` for types, `attribute.rs` for the pure verdict logic, `store.rs` for the file), exported from `lib.rs`.

- `RunRecord` has these fields:
  - `seq`: its number in the file that recorded it.
  - `by`: the runner's lease owner on a mirrored copy; `None` for the queue's own runs.
  - `kind`: `single`, `batch`, `pipeline` or `tree`.
  - `round`: the bisection round, counted from 1, while a failed batch is being narrowed down.
  - `entries`: each entry's id, branch, head, PR number and attempt.
  - `base`: the target tip the run merged onto.
  - `merge`: the commit that was tested.
  - `landed`: the target's commit after the run, when it landed.
  - `landed_entries`: how many entries landed.
  - `started_at`, `ended_at` and `took_ms`.
  - `steps`: the existing `StageMark`s (merge, build, test, land, each with its start, end and pass).
  - `outcome`.
  - `cause`.
  - `tests`: the failing or flaky tests, at most 10.
  - `files`: the conflicted files, at most 10.
  - `reason`: the first line, at most 300 characters.
- `RunResult` is one of: `landed`, `partly`, `failed`, `split` (a batch failed and is being narrowed down), `requeued` (put back untested), `held` or `interrupted`.
- `RunCause` is one of: `clean`, `flaky`, `entry`, `conflict`, `batch`, `target_broken`, `forge`, `lease`, `timeout`, `stall`, `restart`, `runner`, `cancelled` or `other`.
- Each enum has a `#[serde(other)] unknown` variant, so a newer runner never breaks an older reader.
- `RunFacts { base, merge, flaky }` is what the integrator saw during a run. A new default method on the `Integrator` trait, `take_facts()`, returns it. `GitIntegrator` keeps it in a mutex:
  - The base is set in `fetch` and in `fetch_batch`.
  - The merge is set in `check` from the worktree's `HEAD`.
  - The flaky tests are set in `diagnose` when the rerun passes.
  - The processor takes the facts once before a run (which clears them) and once after.

## Attribution

`runs/attribute.rs` turns a run's end into a verdict (outcome, cause, tests, files, reason, landed commit). It is a pure function that tests can run against a table.

- **Single run.**
  - A landing is `landed`, with cause `flaky` when the facts list flaky tests and `clean` otherwise.
  - A failure maps from its `FailureKind`: Conflict→`conflict`, Check→`entry` (the diagnosis already ruled out flakes and a broken main), Refused→`forge`, Cancelled→`cancelled`, Other→`other`. A run cut off at `entry_timeout` is `timeout`.
  - A hold maps from its `HoldKind`: TargetBroken→`target_broken`, ForgeUnavailable→`forge`, LeaseLost→`lease`.
- **Batch or pipeline run.**
  - `Landed` is `landed`.
  - `Partly` is `partly`, with cause `batch`.
  - `Failed` is `split`, with cause `batch` and the failing tests. The bisection rounds that follow name the culprit.
  - `Held` maps as a single run's hold does.
  - `Single` is `requeued`, with cause `timeout` when the batch timed out and `other` otherwise.
- **Tree round.** The verdict comes from the hold and the landed count. All entries landed is `landed`; some is `partly`/`batch`; none is `split`/`batch`; and `requeued`/`timeout` when it timed out.
- **Cut-off runs** are `interrupted`:
  - A planned stop (`put_back_stopped`) is `restart`.
  - A stop for trouble is `runner`.
  - Recovery when the processor starts (an app or runner restart, crash or panic) is `restart`. Its end is the recovery time, and the reason says so.
  - Recovery after a stall (`supervise.rs` `after_step`) is `stall`.
  - A claim that finds an unsaved end is `other`.

The planner (`batch.rs` `Planner`) gains a round counter. A batch failure that starts a narrowing resets it to 0. While a failing prefix is known, `start_run()` counts it up and returns the round; otherwise it returns `None`.

## The file

`runs/store.rs` `RunStore` writes `merge-runs.jsonl` in the queue dir, next to `merge-history.jsonl`, so it survives restarts as the queue file does.

- Appends, mirrors and trims happen under an OS lock on `merge-runs.lock` (`FileLock::exclusive`). They run on a blocking thread and fsync.
- An own run's seq is the newest own seq plus one, found by reading backwards (`history.rs` `BackwardLines`, made `pub(crate)`).
- **Bounded:** past 8 MiB the file is rewritten to its newest 4 MiB of whole lines, through a temp file and a rename. That is roughly a few thousand runs. Readers skip a torn last line.
- `newest(n)` reads backwards, so its cost doesn't grow with the file.
- `mirror(records, owner)` fills in `by` where it's missing. It appends, oldest first, each record whose `(by, seq, started_at)` isn't among the newest 200 local lines.
- A failure to record is logged and never fails the run.

## Wiring

- **Processor.** `processor.rs` is at 497 lines, so `run_one`, `timed_out` and `announce_held` move to a new `processor/single.rs`. A new `processor/runs.rs` holds:
  - a run draft (kind, round, entries, start) that turns into a record;
  - `MergeQueue::recent_runs(n)`;
  - `MergeQueue::mirror_runs`, which skips file IO when the page's newest run is the one mirrored last (an in-memory mark in `Inner`);
  - `Processor::recover_for(cause, why)`. `recover()` calls it with `restart` and the stall path calls it with `stall`.
- **Each run's step marks** come from the first entry's feed marks, read before the existing `take_marks` calls in `run_one`, `batch_landed`, `put_back`, `round_ended` and `put_back_stopped`.
- **Runner API.** `RunnerPage` gets `recent_runs: Vec<RunRecord>`. It is skipped when empty, defaults when missing (an older runner), and decoded leniently: each record decodes on its own and a bad one is dropped, so the page itself never fails. `QueueRunner::page` fills it with the newest 20, with `by` set to the lease owner. An older hub ignores the field, because `RunnerPage` doesn't deny unknown fields.
- **Hub mirror.** `RunnerLink::poll` calls `local.mirror_runs(&page.recent_runs, &page.owner)` after the entry mirror and logs any error. The hub's file then holds the runner's runs together with any it ran itself in fallback.
- **queue_status.** `ChannelQueue` (`factory/service/coordinators.rs`) gets `runs` from `queue.recent_runs(50)`. A new `coordinator_view/queue/runs.rs` builds `recent_runs` and `run_stats`, which `QueueStatusTool::execute` adds as it does `testing.live`.
  - Each run in `recent_runs` lists: run (`r57`), by, kind, round, entry ids with PRs, short base/merge/landed, start and end, seconds, step seconds, outcome, cause, the first 3 tests, the first 5 files and the reason.
  - `run_stats` covers the listed runs: the number of runs, since when, counts by outcome and by cause, and minutes by cause.
  - A new optional `runs` argument (0 to 50, default 10) goes into the tool's schema and description.

## Tests

Each of these fails without the change:

- `runs/attribute` is table-driven over every `RunOutcome`, `FailureKind`, `HoldKind`, `BatchOutcome`, timeouts, flaky facts and each interruption, checking the outcome and cause that come out.
- `runs/store`:
  - seqs count up and survive a reopen;
  - own seqs stay right after mirrored lines;
  - the file is trimmed to the newest lines once it passes a small test limit;
  - a torn last line is skipped;
  - mirroring is idempotent and fills `by`.
- `RunnerPage` round trip:
  - a page with runs round-trips;
  - old JSON without the field decodes with no runs;
  - one bad record is dropped and the rest kept;
  - new JSON decodes into an old-shaped struct.
- `Planner`: round numbers count up through a narrowing.
- New `tests/it/run_record.rs` (`mod run_record;` in `tests/it/main.rs`):
  - A real-git batch of a, bad, c records the batch as split/batch, round 1 of a as landed/clean, round 2 of bad as failed/entry, then c as landed. It also checks the base, merge, landed and steps, and that a reopened queue reads the same runs.
  - A running entry left in the queue file is recorded as interrupted/restart by `recover()`.
- A planned stop is recorded as interrupted/restart, in `processor/stop/tests.rs`.
- The hub mirror, in a new `tests/it/runner_runs.rs` with a fake `RunnerApi`: runs are mirrored with `by`, a second poll adds no duplicates, and a new run is appended.
- `aura-app` `queue/runs.rs` tests check the JSON fields, the stats and the empty case.

## Docs, changelog and checks

- In `docs/merge-queue-reliability.md`, mark fix 4 as done in the table and in section 6, and add a "Fixed by `aura/merge-queue-run-record-rus399`" note under section 5. Also add a short "Reading the run record" section: where the file lives, what each field and cause means, how a batch failure and its rounds read in order, and how to work out failure rate and cost per cause from `recent_runs`/`run_stats` or from the jsonl with `jq`.
- Add `repos/aura-harness/changelog.d/merge-queue-run-record-rus399.md` with a `### ` title and an `Added` section.
- In `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and `cargo test -p aura-app coordinator_view`, plus `bash scripts/check_file_size.sh`. No dependencies are added, so hakari isn't affected. Then `git_ship`.

## Decisions

- The runs ride on the existing page, not a new endpoint. The node and node client need no changes, and older peers are handled by serde defaults. The cost is about 20 small records per poll.
- The hub keeps a durable copy of the runner's runs in its own `merge-runs.jsonl` rather than in memory. That way `queue_status` reads one source and survives app restarts.
- A failed batch's cause is `batch`. Its rounds, numbered in `round`, carry the culprit's own cause.
- `FailureKind::Other` stays `other`, not `runner`, because the queue can't yet tell a git error from a missing branch (fix 8). Timeouts, stalls, restarts and stops for trouble get their own causes.
- Step times cover the last attempt of a run whose target moved during its checks: the feed resets its marks at each new merge step.
- The base and merge commits are recorded for single and batch runs. Pipelines and tree rounds record their base and landed commit; their merge commit is recorded only when it went through `check`.
