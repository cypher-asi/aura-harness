---
name: 'Queue runner: fix the stall after a landing push, and make heal''s restart real'
overview: 'The cloud runner froze because of a futurelock: a lease renewal came due while its landing push held the lease''s lock. Fix how the renewal is driven so this can''t happen again. Then give the node a real restart of its queue runner, and have the hub''s self-heal use it instead of reconnecting to the same stuck process.'
created_at: 2026-12-03T22:16:07Z
author: 504d57f64129b544240fe9cbb9a07ab514a31b795a1b0ab1975eda57bbd02802
model: claude/claude-opus-5-5
machine: aura-rus301-504d
todos:
- id: branch
  content: git_start_task, then merge RUS300's branch origin/aura/queue-stuck-on-a-landing-it-never-record-rus300
  status: pending
- id: fix-renew
  content: 'processor/lease.rs: poll the step and keep_renewing side by side (step_renewing_every), with docs'
  status: pending
- id: test-renew
  content: 'processor/lease/tests.rs: renewal waiting on the landing''s lock never stops the run; renewals continue'
  status: pending
- id: runner-restart
  content: 'runner.rs: bounded stop, keep forge/times, QueueRunner::restart, RunnerApi::restart default; test in tests/it/runner.rs'
  status: pending
- id: node-route
  content: aura-node POST /v1/queue/restart handler + route + docs table; NodeClient::restart; node test
  status: pending
- id: hub-heal
  content: RunnerLink::restart; heal restart_in_place with fallback to try_start; aura-app test
  status: pending
- id: docs
  content: docs/merge-queue-runner.md updates and changelog.d entry
  status: pending
- id: verify-ship
  content: fmt, clippy, crate tests, file-size check, then git_ship
  status: pending
---

# Queue runner: fix the stall after a landing push, and make heal's restart real

The cloud runner froze because of a futurelock: a lease renewal came due while its landing push held the lease's lock. Fix how the renewal is driven so this can't happen again. Then give the node a real restart of its queue runner, and have the hub's self-heal use it instead of reconnecting to the same stuck process.

## Todos

- [ ] git_start_task, then merge RUS300's branch origin/aura/queue-stuck-on-a-landing-it-never-record-rus300
- [ ] processor/lease.rs: poll the step and keep_renewing side by side (step_renewing_every), with docs
- [ ] processor/lease/tests.rs: renewal waiting on the landing's lock never stops the run; renewals continue
- [ ] runner.rs: bounded stop, keep forge/times, QueueRunner::restart, RunnerApi::restart default; test in tests/it/runner.rs
- [ ] aura-node POST /v1/queue/restart handler + route + docs table; NodeClient::restart; node test
- [ ] RunnerLink::restart; heal restart_in_place with fallback to try_start; aura-app test
- [ ] docs/merge-queue-runner.md updates and changelog.d entry
- [ ] fmt, clippy, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## Why the runner stopped

I couldn't reach the runner machine's node log from this VM. The cause follows from the code and from what the remote shows now:

- The lease ref is `34a9a64`, committed at 21:20:33 with `{"owner":"runner:aura-queue-8ca31cee","epoch":7,"expires_at":"21:30:33"}`. That is the lease commit of the fenced landing push. Nothing came after it.
- `aura/consistent-ui-components-rus277` still points at `299aab1d`. The runner deleted the branches of every earlier landing (q33, q819, q846), so it never got as far as `delete_branch`.
- The merge commit `299aab1d` is dated 21:15:37, so the step started at about 21:15:30.

The renewal runs in `step_renewing` (`crates/exec/aura-exec-merge-queue/src/processor/lease.rs`):

```rust
tokio::select! {
    done = &mut step => return done,
    _ = renew.tick() => {
        let ownership = self.queue.inner.integrator.own_landing().await; // awaited inside the arm
        ...
    }
}
```

The step's landing push is `RemoteLease::push_fenced` (`src/lease.rs`). It holds the lease's `held` mutex across the whole `git push --atomic`. A renewal (`own_landing` → `RemoteLease::claim`) locks the same mutex. Renewals tick every 60 s from the start of the step, and the step started at about 21:15:30, so one came due at about 21:20:30. That was exactly while the push was running.

- The select entered the renewal arm.
- The renewal waited for the mutex, which the step future still held.
- The step future was no longer polled while the arm was awaited.

The git child finished on its own, so main and the lease moved on GitHub. But the Rust future never resumed to see it. Its 5-minute git timeout lived inside that same unpolled future, so it never fired. The processor task waited forever:

- no lease write after 21:20:33
- no branch delete
- no `finish` saved

The HTTP routes kept serving the queue file, with q36 `running`. This is a classic futurelock, and it is our bug. It hits roughly whenever a renewal tick falls inside the few seconds of a landing push, so it is rare but certain to recur. The batch landing uses the same `push_fenced`, so it has the same exposure.

The futurelock is cancel-safe. `run_loop` selects on the cancel token, and that drops the whole step, mutex guard included. So `QueueRunner::stop` (the user's **stop queue runner**) frees the stuck runner. A replacement runner then recovers q36 and finds its head on main.

## Fix 1: never await a renewal in place of the step

In `processor/lease.rs`, the step and the renewals become two futures polled side by side:

- `step_renewing` calls `step_renewing_every(RENEW)`. The period is a parameter only so tests can use a short one.
- `step_renewing_every` pins `process_step()` and a new `keep_renewing(every)`, then `select!`s on both. When the step ends, it returns. If `keep_renewing` ever returned, the arm would just `step.await`, so there is no `unreachable!`.
- `keep_renewing` uses `tokio::time::interval(every)` with `MissedTickBehavior::Delay`. It skips the immediate first tick, as today. It then loops: tick, `own_landing().await`, and warn when not `Owned`.

A renewal that waits for the push's lock no longer stops the push from being polled. The push finishes, drops the lock, and the renewal then goes through. The module docs will say why the two must never be nested, and will name q824.

Tests go in a new `processor/lease/tests.rs`, added as `#[cfg(test)] mod tests;` in `processor/lease.rs`. They reuse `open`, `request` and `processor` from `processor/tests.rs`:

- **`a_renewal_due_while_the_landing_holds_the_lease_never_stops_the_run`.** It uses a fake `Integrator`. Its `integrate` holds a shared `tokio::sync::Mutex` for 300 ms and returns `Merged`. Its `own_landing` counts the call, then takes the same mutex. The test runs `step_renewing_every(20ms)` under a 10 s timeout and asserts that the step ended, the entry is merged in the queue file, and at least one renewal started during the landing. Without the fix this hangs until the timeout, every time.
- **`renewals_go_on_while_a_long_run_holds_no_lock`.** `integrate` sleeps 200 ms without the lock. The test asserts at least 3 renewals, so the lease is still kept alive during long checks.

## Fix 2: a restart that really replaces the runner

Today a heal restart calls `CloudHub::start_queue_runner`, which ends with `POST /v1/queue/start`. The node answers with the runner already in its slot when the spec matches, so the stuck processor stays. The fix is to restart the runner on its node:

- **Library (`src/runner.rs`).**
  - `QueueRunner` keeps its `forge: Option<Arc<dyn Forge>>` and `times: LeaseTimes`, and gains `pub fn forge(&self)`.
  - `stop()` gets a bound, `STOP_WAIT` of 30 s. It cancels, waits for the task at most that long, then aborts it with a warning. `release()` inherits the bound, so a stop can no longer hang.
  - New `pub async fn restart(&self) -> Result<QueueRunner, QueueError>` does `stop()`, then `QueueRunner::start(spec, forge, times)`. The old lease isn't released. The new runner has the same owner, so it takes its own lease back at the same epoch, and the hub's gate never opens. Its processor recovers the run the old one left `running`. The rerun finds the head on the target and records it merged (`already_landed` / `merge()`), without landing it twice.
  - `RunnerApi` gains `async fn restart(&self) -> Result<RunnerPage, RunnerError>`. Its default refuses, so the existing fakes and the in-process impl compile unchanged.
- **Node (`crates/surface/aura-node/src/gateway/handlers/cloud/queue.rs`).** New `queue_restart_handler` for `POST /v1/queue/restart`.
  - It runs under the slot lock: it takes the running runner (`409` when none runs), calls `restart()`, starts `scan_github` with the runner's forge, puts the new runner in the slot and returns its page.
  - On an error the slot stays empty. Polls then get `409`, and the hub's usual start-every-2-minutes makes a new runner.
  - The route goes in `gateway/middleware/routes.rs`, in the export list and in the route table of `handlers/cloud/mod.rs`.
- **Node client (`crates/engine/aura-engine-cloud/src/hub/node_client/queue.rs`).** `restart` posts to `/v1/queue/restart`. A node from before this change answers `404`, which comes back as a `RunnerError`.
- **Hub link.** `RunnerLink::restart(&self) -> Result<(), RunnerError>` in `src/runner/link.rs` calls `api.restart()`. The next poll mirrors what the new runner recovered.
- **Hub heal (`crates/surface/aura-app/src/event_loop/factory/runner/heal.rs`, `runner.rs`).** New `RunnerHook::restart_in_place()` returns `true` when the linked runner restarted. It returns `false` with no link or a refusal, and the refusal is logged. In `run`, a `Step::Restart` tries `restart_in_place` first. Only when that returns `false` (an older node, or one that can't be reached) does it fall back to `try_start` as today. The hand-back 10 minutes later stays as the last resort.

Tests for fix 2:

- **`tests/it/runner.rs`: `a_restart_replaces_a_runner_stuck_on_a_run_that_landed`.** Main's check waits for a file that never appears, so the entry stays `running`. The test lands the branch on origin's main from outside, then calls `runner.restart()`. The new runner shows the entry merged, the check never finished, and main moved only once.
- **Node test in `gateway/handlers/cloud/tests/queue.rs`.** Same setup over HTTP. A second `POST /v1/queue/start` with the same spec still shows the entry `running`, which is today's restart doing nothing. `POST /v1/queue/restart` then gets it merged within 30 s. With no runner, restart answers `409`.
- **`aura-app` `runner/tests.rs`.** A fake `RunnerApi` counts restarts. `restart_in_place` returns `true` and calls it once when the node restarts, and returns `false` when the node refuses or no link exists.

## Branch, docs and file sizes

- I'll work on a fresh branch from `git_start_task`, with RUS300's `origin/aura/queue-stuck-on-a-landing-it-never-record-rus300` merged in. My changes touch the same `runner/link.rs` and `docs/merge-queue-runner.md`. I won't touch RUS299's `src/lease.rs` / `lease/stale.rs` work.
- `docs/merge-queue-runner.md`:
  - Add `POST /v1/queue/restart` to the §3 API table.
  - In §4 / §6, say that the heal's restart replaces the runner's queue on its node and falls back to a start on older nodes.
  - Add two rows to §10: "lease renewal due during the landing push" (the futurelock and its fix), and "runner answers but its processor is stuck" (restart, bounded stop, hand-back).
- Changelog: `repos/aura-harness/changelog.d/<branch suffix>.md`, under "Fixed".
- Size limits: `link.rs` is 464 lines on RUS300's branch and gains about 10. `aura-app` `runner.rs` is 476 and stays about the same, because the new logic lives in `heal.rs`. I'll check with `bash repos/aura-harness/scripts/check_file_size.sh`.
- Before shipping I'll run these, then `git_ship`:
  - `cargo fmt`
  - `cargo clippy -p aura-exec-merge-queue -p aura-node -p aura-engine-cloud -p aura-app --all-targets -- -D warnings`
  - `cargo test -p aura-exec-merge-queue`
  - the node's queue tests and the `aura-app` runner tests

## What the user has to do

- **Now:** the runner on `aura-queue-8ca31cee` runs the old build and stays stuck until it is stopped. Use **stop queue runner** on the HOST tab, or `/cloud stop-runner`. That works on the stuck runner because the futurelock is cancel-safe. The hub then takes the expired lease and lands q36 (found on main) and the rest locally.
- **After this lands:** update and restart the app, so the hub runs a build with these fixes. The runner gets the hub's build the next time it is made or woken from sleep. One found running keeps its build, since it may be landing.
