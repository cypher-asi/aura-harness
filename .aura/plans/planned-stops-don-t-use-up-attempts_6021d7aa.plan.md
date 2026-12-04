---
name: Planned stops don't use up attempts
overview: 'A stop the queue chose (cancel of its processor: runner stop, restart, release/hand-back, node SIGTERM, app quit) puts its run back uncharged, letting a landing already under way finish first within a short grace; only a run found still running at the next start (crash, kill, stall, panic) counts toward the three attempts.'
created_at: 2026-12-04T04:34:34Z
author: ade45af1a9d6e434a85c801def8d4320002a233311dc64d08110788a8599a791
model: claude/claude-opus-5-5
machine: aura-rus313-ade4
todos:
- id: branch
  content: git_start_task for the work
  status: pending
- id: state
  content: Add QueueState::put_back_stopped in state/stop.rs with unit tests
  status: pending
- id: processor
  content: Add processor/stop.rs (put-back, landing grace) and rework next_step in supervise.rs
  status: pending
- id: proc-tests
  content: 'Processor tests: three clean stops uncharged, crash still charged, landing finishes'
  status: pending
- id: runner-test
  content: Rewrite the runner mid-check test as three planned stops, then land once
  status: pending
- id: node
  content: Stop the hosted runner after serve returns in aura-node
  status: pending
- id: app
  content: 'App: Processors holder in service/stop.rs, stop them in shut_down_within'
  status: pending
- id: docs
  content: Roadmap item 3 done with decisions, runner doc line, changelog entry
  status: pending
- id: verify
  content: cargo fmt, clippy and tests for the three crates, file size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Planned stops don't use up attempts

A stop the queue chose (cancel of its processor: runner stop, restart, release/hand-back, node SIGTERM, app quit) puts its run back uncharged, letting a landing already under way finish first within a short grace; only a run found still running at the next start (crash, kill, stall, panic) counts toward the three attempts.

## Todos

- [ ] git_start_task for the work
- [ ] Add QueueState::put_back_stopped in state/stop.rs with unit tests
- [ ] Add processor/stop.rs (put-back, landing grace) and rework next_step in supervise.rs
- [ ] Processor tests: three clean stops uncharged, crash still charged, landing finishes
- [ ] Rewrite the runner mid-check test as three planned stops, then land once
- [ ] Stop the hosted runner after serve returns in aura-node
- [ ] App: Processors holder in service/stop.rs, stop them in shut_down_within
- [ ] Roadmap item 3 done with decisions, runner doc line, changelog entry
- [ ] cargo fmt, clippy and tests for the three crates, file size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

`QueueState::claim_next` and `claim_batch` add one to an entry's `attempts` (`state.rs` `start`). When a processor's loop is cancelled (`MergeQueue::run` in `processor/supervise.rs`, select on `cancel.cancelled()` returns `Next::Cancelled`), the run is dropped and the entry stays `Running` on disk. The next processor's `recover` puts it back but keeps the attempt, and fails it once `attempts >= max_attempts` ("interrupted 3 times while merging"). So every planned stop is billed like a crash:

- `QueueRunner::stop` (cancel, then 30 s `STOP_WAIT` before abort), used by `restart` (`/v1/queue/restart`) and `release` (`/v1/queue/release`, the app's hand-back).
- The app quitting: its local processor (`factory/service.rs` `spawn_processor`) is never cancelled or awaited at shutdown, so the runtime drops it mid-run.
- A node stopped with SIGTERM: `Node::run` returns after `serve` without stopping the hosted runner.

Lease handover on the app side is already uncharged (`state/mirror.rs` `wait_again`), as are holds and batch put-backs (`QueueState::release`). The upgrade recycle only happens once the runner is drained or idle (`supervisor.rs` `upgrade`), so it cuts nothing off in the normal case.

## The change: a clean stop is its own marker

When the loop is cancelled mid-step, it puts its own runs back uncharged before it returns. The put-back written to the queue file is the clean stop marker the roadmap asks for: anything still `Running` at the next start had no clean stop and is charged by `recover` exactly as today (crash, kill, abort after `STOP_WAIT`, panic, stall cut-off).

- Add `QueueState::put_back_stopped(now) -> Vec<EntryId>` in a new `state/stop.rs`: every `Running` entry with `tested_by == None` (this queue's own runs, never a mirrored one) goes back through the existing `release`, uncharged, with the detail "stopped for a restart; queued again". `state.rs` gets `mod stop;` and its `recover` doc says only unclean stops count.
- Add `processor/stop.rs` with `Processor::put_back_stopped()` (saves the change, drops the entries' stage marks, ends the feed as "did not land", announces `Changed`, logs at info; a save error is logged and the entry is then charged at the next start as before) and `MergeQueue::finish_landing(step)`.
- **Landing picks up rather than starts over.** `finish_landing` looks at `feed.phase()`: when the run is in `Stage::Land`, it keeps polling the step for `LAND_GRACE` (25 s, under the runner's 30 s `STOP_WAIT`) so a push under way finishes and is recorded merged; otherwise, or past the grace, the step is dropped (checks' process groups die with it, as today). A run cut off after its push reached main is still found on the target by its next run ("already on the target"), so nothing lands twice.
- Rework `next_step` in `supervise.rs`: pin the `step_renewing()` future in a block; on cancel, call `finish_landing`, drop the step, handle a finished step through the same `after_step` used for normal ends (extracted from today's match), then `put_back_stopped` and return `Next::Cancelled`. Stall cut-offs and save errors keep their current handling and stay charged.
- `processor.rs`: add `mod stop;` and reword the recovery invariant (stays under 500 lines; it is at 493).

## Callers that must stop cleanly

- **Runner** (`runner.rs`): no code change; `stop`, `restart` and `release` already cancel and wait 30 s, which now runs the clean put-back. Update the `stop` doc comment.
- **Node** (`aura-node/src/node/mod.rs`): keep an `Arc` of `state.queue` before `create_router`, and after `serve` returns (SIGTERM or Ctrl-C) take the runner out of the slot and `stop()` it, bounded by a 40 s timeout. This also prepares for systemd restarts (roadmap 3.1).
- **App** (`aura-app/src/event_loop/factory/service/stop.rs`, new): a `Processors` holder (a `stopping` token, child of `quit`, plus the processors' `JoinHandle`s) replaces the inline spawn in `spawn_processor`; `pub(crate) async fn stop_processors(deadline)` cancels them and awaits each until `deadline`. `lifecycle.rs` `shut_down_within` spawns it with the same deadline as the turns' grace at the start of the shutdown and awaits it at the end, so it adds no time to quitting. `service.rs` is at 488 lines, so the new code lives in the submodule.

## Tests

- `state/stop.rs` unit tests: three claim/put-back cycles leave the entry queued with attempts 0 and `recover` then fails nothing; a mirrored run (`tested_by` set) is left alone; after three clean stops, three unclean ones still fail the entry with "interrupted 3 times".
- `processor/stop/tests.rs`: three `MergeQueue::run` + cancel cycles on a hanging integrator, each on a freshly opened queue (a restart), leave the entry queued with attempts 0, and it then lands with attempts 1; a run cut off without a clean stop (future dropped) is still charged; an integrator that is in `Stage::Land` when the cancel comes finishes and is recorded merged.
- `tests/it/runner.rs`: turn `a_runner_cut_off_mid_check_recovers_the_entry_and_lands_it_once` into three planned stops mid-check (each leaves the entry queued with attempts 0), then a start that lands it once with attempts 1 and main moved once.
- Run `cargo test -p aura-exec-merge-queue`, `cargo test -p aura-app` (factory and lifecycle tests), `cargo test -p aura-node`, `cargo clippy` for the three crates, `cargo fmt`, and `scripts/check_file_size.sh`.

## Docs and changelog

- Roadmap (`docs/merge-queue-roadmap.md`): mark work item 3 done, set the incident table row to the fix, and add the choices below to Decisions.
- `docs/merge-queue-runner.md` line 746: a crash is still charged; a stop, restart or release isn't.
- `repos/aura-harness/changelog.d/planned-stops-don-t-use-up-attempts-rus313.md`.

## Decisions

- **The put-back is the clean stop marker**, not a separate file: a stop that couldn't save it is treated as a crash, which is the safe side.
- **Recycles for trouble still count.** The supervisor hibernates a runner that went silent, let its lease lapse or whose run hasn't moved for 3 h; the run it cuts off may be the cause, and charging it keeps a poison entry from looping. The upgrade recycle waits for a drain, so it cuts nothing off.
- **Landing grace is 25 s**, inside the runner's 30 s stop wait and the hub's 2 min restart limit. The app gives a landing only its 5 s shutdown grace; a landing still pushing then is charged as before (local landing only).
- **Full mid-step resume stays with work item 3.4** (deterministic merges); this item only lets a landing under way finish and relies on the existing "already on the target" check.
