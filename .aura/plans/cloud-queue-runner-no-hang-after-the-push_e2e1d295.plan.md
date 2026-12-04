---
name: 'Cloud queue runner: no hang after the push'
overview: 'Find and fix why the cloud merge-queue runner hung after its landing push (q824, q844). Building on ENG22''s hub-side heal, add three runner-side guards: a watchdog that abandons a stuck step and restarts the processor, a time limit on runner starts, and a busy runner that takes the hub''s newer build at a safe point between entries.'
created_at: 2026-12-04T02:38:37Z
author: e6c978778c34ccc0b51a9dbed54e0a282115b30c1d676fc40b3716a34a16177f
model: claude/claude-opus-5-5
machine: aura-rus308-e6c9
todos:
- id: branch
  content: git_start_task, then merge ENG22's lease-aware heal branch
  status: pending
- id: watchdog
  content: 'Processor watchdog: watchdog.rs, Stepped/LoopEnd, restart on stall, fix lease unit tests'
  status: pending
- id: watchdog-test
  content: 'tests/it/watchdog.rs: stuck push abandoned and lands once; long healthy run untouched'
  status: pending
- id: start-limit
  content: QueueRunner::start_within + START_LIMIT, QueueError::TimedOut, node client start timeout
  status: pending
- id: start-test
  content: 'tests/it/runner_start.rs: FIFO queue file, start gives up in time'
  status: pending
- id: drain
  content: 'Drain: processor/drain.rs, MergeQueue::drain_for/drained, run_loop check, RunnerPage.drained, RunnerApi/QueueRunner/RunnerLink drain'
  status: pending
- id: drain-test
  content: 'tests/it/drain.rs: safe point, resume, hold expiry, QueueRunner page'
  status: pending
- id: node-route
  content: aura-node POST /v1/queue/drain route, handler and unit test
  status: pending
- id: cloud
  content: 'aura-engine-cloud: NodeClient::drain, StartedRunner.build, update_queue_runner, build_due, START_TIMEOUT'
  status: pending
- id: app
  content: aura-app runner/update.rs and runner.rs wiring with unit tests
  status: pending
- id: docs
  content: Update docs/merge-queue-runner.md and add changelog entry
  status: pending
- id: checks
  content: fmt, clippy, crate tests, file-size check
  status: pending
- id: ship
  content: git_ship and report the cause to COO2
  status: pending
---

# Cloud queue runner: no hang after the push

Find and fix why the cloud merge-queue runner hung after its landing push (q824, q844). Building on ENG22's hub-side heal, add three runner-side guards: a watchdog that abandons a stuck step and restarts the processor, a time limit on runner starts, and a busy runner that takes the hub's newer build at a safe point between entries.

## Todos

- [ ] git_start_task, then merge ENG22's lease-aware heal branch
- [ ] Processor watchdog: watchdog.rs, Stepped/LoopEnd, restart on stall, fix lease unit tests
- [ ] tests/it/watchdog.rs: stuck push abandoned and lands once; long healthy run untouched
- [ ] QueueRunner::start_within + START_LIMIT, QueueError::TimedOut, node client start timeout
- [ ] tests/it/runner_start.rs: FIFO queue file, start gives up in time
- [ ] Drain: processor/drain.rs, MergeQueue::drain_for/drained, run_loop check, RunnerPage.drained, RunnerApi/QueueRunner/RunnerLink drain
- [ ] tests/it/drain.rs: safe point, resume, hold expiry, QueueRunner page
- [ ] aura-node POST /v1/queue/drain route, handler and unit test
- [ ] aura-engine-cloud: NodeClient::drain, StartedRunner.build, update_queue_runner, build_due, START_TIMEOUT
- [ ] aura-app runner/update.rs and runner.rs wiring with unit tests
- [ ] Update docs/merge-queue-runner.md and add changelog entry
- [ ] fmt, clippy, crate tests, file-size check
- [ ] git_ship and report the cause to COO2

<!-- end of generated header: edit below -->

## What happened at q844

At q844 the runner hit the same deadlock that hung q824. It was running a build from before the q824 fix. The evidence is in `git log --first-parent origin/main`:

- The fix (`Processor::step_renewing_every`, branch commit `cbbbd2ef21`) reached main as **q854 at 00:10:10Z on 2026-12-04, landed by the runner itself**.
- The hub landed q848 at 23:48Z, so the runner was stopped and started again shortly before 00:10. Whatever build it got then came from before the fix was on main.
- From 00:10 to 01:26 the runner landed q56 and q831 to q844. The longest gap was 16 minutes, and a runner only hibernates after 2 hours idle. `hub/queue_runner.rs` says a runner found running "keeps its build until it next sleeps", so it never picked up the fix.
- At 01:26:39 a lease renewal came due during q844's fenced push. The old processor awaited that renewal instead of the run. The renewal waited for the lease lock, which only the unpolled push could free. The symptoms match exactly: main and the lease moved on GitHub, but the branch was never deleted, the landing was never reported and the lease was never renewed again.

I also checked the current landing path for any other unbounded await. `RemoteLease::push_fenced` uses git with a 5 minute timeout and `kill_on_drop`. `delete_branch` is a bounded push. `Login::of` runs `gh auth token` under gh's timeout. The queue file lock waits at most `STATE_LOCK_WAIT`. So on today's build, a stuck push can't hold the lease lock longer than one git timeout.

**The fix for the cause is item 3:** the runner now picks up the hub's build promptly. Items 1 and 2 make sure that if the runner's own build ever locks up like this again, it recovers by itself.

## Branch

I start the task with `git_start_task`, then merge `origin/aura/lease-aware-merge-queue-heal-eng22` into my branch. ENG22's heal is still in the merge queue, and building on it avoids conflicts in `aura-app` `runner.rs` and in the docs. ENG22's hub-side rule (restart after the lease has been dead for 3 minutes, hand back 5 minutes later) stays as the outer backstop. The runner's own watchdog acts first, at about 10 minutes.

## Item 1: a watchdog inside the processor

The watchdog lives in `crates/exec/aura-exec-merge-queue/src/processor`, so the hub's own processor gets it too.

- New `processor/watchdog.rs` adds `Watch`, which records when the current lease renewal started. `keep_renewing` marks a renewal as started before `own_landing()` and finished after it, whatever the outcome.
- If one renewal has been pending for `STALL_AFTER`, the step counts as stuck. `STALL_AFTER` is 10 minutes, the lease's ttl: by then the lease has lapsed, so abandoning the run gives nothing up. A push near its own 5 minute timeout stays well inside the limit. Measuring a pending renewal, rather than time since the last beat, means a long healthy run between renewals is never flagged.
- In `processor/lease.rs`, `step_renewing_every(every, stall)` returns a new `Stepped` enum: either `Ran(result)` or `Stalled(waited)`. The run, the renewals and the watchdog are polled side by side.
- In `supervise.rs`, `run_loop` returns a `LoopEnd` of `Cancelled` or `Stalled`. On `Stalled` it logs an error and returns. That drops the step future (the git child is killed and the lease lock is freed) and the `ProcessorLock`. `MergeQueue::run` then starts a new processor after `RESTART_AFTER`, as it does after a panic. I'll split `run_loop` so it stays under 50 lines.
- The lease is not released. The new processor takes back its own lease (same owner, `may_take`), as `QueueRunner::restart` already does.
- **Nothing lands twice:** the recovered entry goes back to waiting, is charged an attempt, and runs again. If the abandoned push had landed, the rerun finds the head on the target (`already_landed`) and records it merged without pushing.
- I update the existing unit tests in `processor/lease/tests.rs` for the new signature.

Two new tests go in `tests/it/watchdog.rs`, using `#[tokio::test(start_paused = true)]` and a fake `Integrator`:

- In the first, the fake's first `integrate` takes a shared lease lock, marks the change as pushed and then never returns. Its renewals take the same lock. The test asserts the entry ends merged within one virtual hour, with exactly one push and two runs. Without the fix the run stays stuck until the 3 hour entry timeout, so the test fails.
- In the second, a 45 minute run that doesn't hold the lock is never abandoned: it runs once and ends merged.

## Item 2: a time limit on runner starts

`QueueRunner::start` runs inside the node's queue slot lock (`queue_start_handler`, `queue_restart_handler`). If it hung, every `/v1/queue/*` route would hang with it, the in-place restart included.

- `runner.rs` gets `START_LIMIT` (60 s) and `QueueRunner::start_within(spec, forge, times, limit)`. `start` calls it with `START_LIMIT`, and so does `restart`. A start that runs past the limit fails with a new `QueueError::TimedOut { what, after }`. No other crate matches `QueueError` exhaustively.
- A restart is now bounded by 30 s to stop plus 60 s to start, which fits inside the hub's 2 minute `RESTART_TIMEOUT`. The node client's `start` call gets a 90 s timeout instead of the default 30 s, so the hub doesn't give up on a slow start that is still within the limit.
- On the hub side, `CloudHub::start_queue_runner` (and the new update below) is wrapped in `START_TIMEOUT` (60 minutes, longer than a base snapshot build plus a cold clone). It fails with `CloudError::Timeout`. Without this, a hung start would freeze the app's runner loop, and with it the polls, ENG22's heal and the hand-back. A small unit test with paused time covers the wrapper.

Test in `tests/it/runner_start.rs` (unix only, with git): the queue file is a FIFO that nobody writes, like a disk that stopped answering. `start_within(…, 500 ms)` must return `TimedOut` well inside an outer 30 s timeout. The test then opens the FIFO with a non-blocking writer so the blocked reader ends and the runtime can shut down. Without the fix, start never returns and the outer timeout fails the test.

## Item 3: a busy runner takes the hub's newer build between entries

The hub asks the runner to **drain**: finish the entry under test and start nothing new. Once the runner reports it is drained, the hub installs its build, claims the node again, starts the runner and links to it.

**Runner side (aura-exec-merge-queue)**

- New `processor/drain.rs` keeps `Drain { until, stepping }` in memory under one mutex in `Inner`. A restart clears it, which is what we want after an update.
- `MergeQueue::drain_for(hold)` sets `until = now + hold`. Each ask renews the hold; a zero hold ends the drain and wakes the processor.
- `MergeQueue::drained()` is true when a drain is in force and no step runs.
- `run_loop` checks the drain and marks a step as running under the same lock, through a guard that clears the flag on drop, right before `step_renewing`. So once `drained()` has said true, no step can start until the drain ends or its hold runs out.
- While drained, the loop still runs `wait_for_landing` every `POLL`. The lease keeps being renewed, so ENG22's dead-lease rule doesn't fire.
- `RunnerPage` gets `drained: bool` (serde default, skipped when false). `runner.rs` gets the wire type `DrainRequest { hold_secs }`.
- `RunnerApi::drain(hold)` refuses by default, so older runners say no. `QueueRunner` implements it.
- `RunnerLink::drain(hold) -> Result<bool, RunnerError>` goes in a new `runner/link/drain.rs`, because `link.rs` is already at 482 lines.

**Node:** a `POST /v1/queue/drain` route and `queue_drain_handler`, with a unit test in `handlers/cloud/tests/queue.rs`.

**Hub (aura-engine-cloud)**

- `NodeClient` implements `drain`.
- `StartedRunner.build` holds the build the node reports at its last claim. `claim_runner` now returns it, and takes an `install` flag instead of `quiet`.
- `start_queue_runner` and the new `update_queue_runner` share one start function. The update installs the hub's build even though the runner was found running.
- `queue_runner_build_due(runner_build)` returns the hub's cloud build when it differs. It uses the cached `hub_build()`, which only changes when the user rebuilds the app, so updates are rare.

**App (aura-app):** new `event_loop/factory/runner/update.rs`. `runner.rs` only gets a few added lines: the `runner_build` and `updates` fields, recording the build in `link_to`, and one call in the loop when the runner is healthy and the heal says wait. On each poll:

- If the runner's build is due and the last update didn't fail for that build, the hub calls `link.drain(DRAIN_HOLD)` (2 minutes, renewed every poll).
- When the answer is drained, the hub renews the hold with `UPDATE_HOLD` (10 minutes) and runs `update_queue_runner`, then links to the new runner.
- If the update fails, or the new node still reports the old build, the hub records `failed_for = due` and ends the drain with a zero hold. A runner that refuses the drain call (an old node) also gets `failed_for`, and keeps its build until it next sleeps, as before.
- If the hub goes away, the runner resumes by itself within 2 minutes.
- Unit tests cover the decision.

**Why nothing lands twice:** the node restarts only while the runner is drained, so no run is mid-push. If a hold ran out, a cut-off run is still recovered safely. The lease stays with the runner's owner, and the hub's gate stays shut.

Tests in `tests/it/drain.rs`:

- With a paused clock and a fake integrator: a drain asked while q1 runs lets q1 finish, then reports drained, and q2 stays queued. A zero hold lets q2 merge. A hold that runs out lets q2 merge on its own.
- On a real-git `QueueRunner`: `RunnerApi::drain` makes the page report drained, and an entry queued meanwhile lands once the drain ends.

Without the fix the API doesn't exist, and a drain that did nothing would let q2 start.

## Docs, changelog, checks

- `docs/merge-queue-runner.md`:
  - The Status bullet on builds says a busy runner now gets the hub's build between entries.
  - §3 lists `POST /v1/queue/drain` and the start limit.
  - §10 adds q844's cause to the lease-renewal row, plus rows for the watchdog, a stuck start and the build update.
  - ENG22's new row ("a busy runner gets the hub's build only when it next sleeps") is updated to match.
- Changelog entry in `repos/aura-harness/changelog.d/<branch>.md`.
- I run these from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue`, `cargo test -p aura-engine-cloud --lib queue_runner`, `cargo test -p aura-node --lib queue`, `cargo test -p aura-app --lib runner`, and `bash scripts/check_file_size.sh`. No dependency changes, so no hakari run. Then `git_ship`.
