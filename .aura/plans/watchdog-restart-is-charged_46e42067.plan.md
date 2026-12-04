---
name: Watchdog restart is charged
overview: First land q890 by resolving its roadmap conflict with main, then, once q890 and RUS316's q892 are both on main, add QueueRunner::stop_for_trouble() (a stop that saves the run back charged one attempt) and switch the node's machine watchdog to it, with tests and corrected docs.
created_at: 2026-12-04T05:34:26Z
author: ade45af1a9d6e434a85c801def8d4320002a233311dc64d08110788a8599a791
model: claude/claude-opus-5-5
machine: aura-rus313-ade4
todos:
- id: q890-merge
  content: Merge main into q890's branch, resolve the roadmap, verify and git_ship
  status: pending
- id: wait
  content: Wait until q890 and q892 are both on main
  status: pending
- id: branch
  content: git_start_task a fresh branch from main
  status: pending
- id: state
  content: Add QueueState::put_back_charged with unit tests
  status: pending
- id: processor
  content: Add charge_next_stop mark and use it in put_back_stopped, with processor tests
  status: pending
- id: runner
  content: Add QueueRunner::stop_for_trouble and an it test on a real runner
  status: pending
- id: watchdog
  content: Switch queue_watchdog to stop_for_trouble and extend its test to check the charge
  status: pending
- id: docs
  content: Roadmap line under item 3, fix q892's uncharged lines, runner doc row, changelog
  status: pending
- id: verify
  content: fmt, clippy, tests for merge-queue and aura-node, file size check
  status: pending
- id: ship
  content: git_ship, wait for it to land, report to COO2
  status: pending
---

# Watchdog restart is charged

First land q890 by resolving its roadmap conflict with main, then, once q890 and RUS316's q892 are both on main, add QueueRunner::stop_for_trouble() (a stop that saves the run back charged one attempt) and switch the node's machine watchdog to it, with tests and corrected docs.

## Todos

- [ ] Merge main into q890's branch, resolve the roadmap, verify and git_ship
- [ ] Wait until q890 and q892 are both on main
- [ ] git_start_task a fresh branch from main
- [ ] Add QueueState::put_back_charged with unit tests
- [ ] Add charge_next_stop mark and use it in put_back_stopped, with processor tests
- [ ] Add QueueRunner::stop_for_trouble and an it test on a real runner
- [ ] Switch queue_watchdog to stop_for_trouble and extend its test to check the charge
- [ ] Roadmap line under item 3, fix q892's uncharged lines, runner doc row, changelog
- [ ] fmt, clippy, tests for merge-queue and aura-node, file size check
- [ ] git_ship, wait for it to land, report to COO2

<!-- end of generated header: edit below -->

## Where things stand

q890 (my planned-stops work, PR #469) can't merge: main moved to `eb11fc54` with q889, which reverted RUS317's systemd secrets file. The only conflict is the Decisions list in `docs/merge-queue-roadmap.md`. My branch still has the "secret placeholders from a file" bullet, which it picked up from an earlier merge of main and which main has since removed, followed by my four item 3 bullets. Main has neither. I checked with `git merge-tree` that no other file conflicts.

q892 (RUS316's machine watchdog, `aura/watchdog-restarts-runner-on-stalled-rus316`) isn't on main yet. Its `queue_watchdog/mod.rs` stops the runner through `HostedRunner::stop_runner`, which calls `QueueRunner::stop()`, so under q890 a watchdog restart would be uncharged. COO2 decided it must be charged one attempt, as a recycle for trouble. Its roadmap text (around "doesn't charge the entry an attempt") and `processor/watchdog.rs` say the opposite, and need correcting once it lands.

## Step 1: land q890 on its own branch

On `aura/planned-stops-don-t-use-up-attempts-2-rus313`, merge `origin/main`. Resolve the roadmap by taking main's side for the secrets bullet, so it stays removed as q889 intends, and keeping my four item 3 decision bullets. Run fmt, the file-size check, clippy and the tests for `aura-exec-merge-queue`, `aura-node` and `aura-app`, then `git_ship` on the same branch, as the queue asked.

## Step 2: wait for both to land

Poll `origin/main` in loops shorter than the 5-minute tool limit until `ee404203` (or its successor) and the rus316 branch merge are both on main. If q892 fails and is reworked, keep waiting. If q890 runs into another conflict, fix it the same way.

## Step 3: the charged stop

On a fresh branch from main (`git_start_task`), in `aura-exec-merge-queue`:

- In `state/stop.rs`, add `QueueState::put_back_charged(now, max_attempts, why) -> Vec<MergeEntry>`. It handles this queue's own running entries (`tested_by` unset) as `recover` does: each keeps the attempt its claim charged, waits again with detail `why`, or fails as "interrupted N times while merging" once it has used `max_attempts`. It returns the failed entries.
- Add a charge mark on the queue: one field in `Inner` in `processor.rs` (at 483 lines, so a few lines of room), `std::sync::Mutex<Option<String>>`, set by a new `pub fn charge_next_stop(&self, why)` in `processor/stop.rs`.
- In `Processor::put_back_stopped` (`processor/stop.rs`), take the mark. With a reason, call `put_back_charged` and announce the entries that failed. Without one, use today's uncharged put-back. Git work under way keeps its 20 s grace either way.
- In `runner.rs`, add `QueueRunner::stop_for_trouble(why)`: mark the stop charged, then `stop()`. An abort after `STOP_WAIT` is charged at the next start anyway, so both paths agree.

## Step 4: switch the watchdog

In `aura-node`, change `HostedRunner::stop_runner` in `handlers/cloud/queue_watchdog/mod.rs` to call `stop_for_trouble("restarted by the machine watchdog: its lease renewal stalled")`. Also correct the module doc and the `Watched::stop_runner` doc: the stop keeps the spec and the lease, but charges the run one attempt.

## Tests

- `state/stop.rs`: a charged put-back leaves the entry queued with attempts 1; three in a row fail it as "interrupted 3 times"; a mirrored run is left alone.
- `processor/stop/tests.rs`: a run cancelled after `charge_next_stop` waits again with attempts 1; three such stops fail it; a plain cancel afterwards is still uncharged.
- `tests/it/runner.rs`: `stop_for_trouble` mid-check on a real runner leaves the entry queued with attempts 1, and it then lands with attempts 2.
- `aura-node` `tests/queue_watchdog.rs`: extend RUS316's test with a run under way, using the never-ending check helper from `tests/queue.rs` (made `pub(super)`). After `hosted.stop_runner()`, the queue file shows the entry queued with attempts 1, and the spec is still kept.

## Docs and changelog

- Roadmap, under item 3: "A watchdog restart (a lease call stuck 6 min, 3.1) is a trouble recycle and is charged one attempt, so an entry that keeps hanging the lease still fails after three; it stops through `stop_for_trouble()`, not the uncharged `stop()`." Fix q892's sentence that says it doesn't charge an attempt, and add the watchdog to the "Recycles for trouble still count" decision.
- `processor/watchdog.rs` and any other q892 line claiming the restart is uncharged: say it uses up one attempt. Found with a grep for "charge", "attempt" and "planned stop".
- `docs/merge-queue-runner.md`: a failure-table row for "Machine watchdog restarts the node", charged one attempt.
- Add `changelog.d/<branch tail>.md`.

## Decisions

- **The charge is a mark on the queue, read at the put-back.** I didn't add a second cancel token. Why: the runner owns the only cancel, and the stop path stays the same, including its grace for git work.
- **A charged stop fails the entry at three attempts as a crash would.** Why: this is what stops a run that always hangs the lease from looping.
