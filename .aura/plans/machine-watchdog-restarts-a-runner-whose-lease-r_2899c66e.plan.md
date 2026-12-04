---
name: Machine watchdog restarts a runner whose lease renewal stalls
overview: The runner machine's node watches the hosted runner's lease renewals. If one has been pending for 6 minutes, the node stops the runner as a planned stop and exits so systemd starts it again. While renewals are healthy the node pings systemd's watchdog, which kills a node that is wedged too badly to do this itself. That finishes section 3.1 of the merge queue roadmap.
created_at: 2026-12-04T04:52:05Z
author: 67f87c0e62fed821bf1d7cfad722c3b25d505b5bfcb03ba77a31c337c7c1dfa2
model: claude/claude-opus-5-5
machine: aura-rus316-67f8
todos:
- id: branch
  content: Start the task branch; merge RUS314's branch if boot.rs isn't on main yet
  status: pending
- id: queue-watch
  content: Move Watch into MergeQueue Inner, mark wait_for_landing's lease call, add renewal_waited on MergeQueue and QueueRunner
  status: pending
- id: queue-tests
  content: 'Merge-queue tests: a stuck renewal shows its wait, a healthy queue shows none'
  status: pending
- id: notify
  content: 'Add queue_watchdog/notify.rs: systemd notify socket sender (path and abstract, Unix only)'
  status: pending
- id: watchdog
  content: Add the queue_watchdog loop (Watched trait, ping, stop then exit 75) and spawn it from Node::run
  status: pending
- id: unit
  content: Add NotifyAccess=main to NODE_UNIT and extend its test
  status: pending
- id: node-tests
  content: 'Node tests: a stalled renewal restarts, a healthy one is pinged, notify socket, env gating'
  status: pending
- id: docs
  content: Update the roadmap 3.1, timers, incidents and decisions, plus merge-queue-runner.md and changelog.d
  status: pending
- id: verify
  content: Run fmt, clippy -D warnings and tests for the three crates, plus the file size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Machine watchdog restarts a runner whose lease renewal stalls

The runner machine's node watches the hosted runner's lease renewals. If one has been pending for 6 minutes, the node stops the runner as a planned stop and exits so systemd starts it again. While renewals are healthy the node pings systemd's watchdog, which kills a node that is wedged too badly to do this itself. That finishes section 3.1 of the merge queue roadmap.

## Todos

- [ ] Start the task branch; merge RUS314's branch if boot.rs isn't on main yet
- [ ] Move Watch into MergeQueue Inner, mark wait_for_landing's lease call, add renewal_waited on MergeQueue and QueueRunner
- [ ] Merge-queue tests: a stuck renewal shows its wait, a healthy queue shows none
- [ ] Add queue_watchdog/notify.rs: systemd notify socket sender (path and abstract, Unix only)
- [ ] Add the queue_watchdog loop (Watched trait, ping, stop then exit 75) and spawn it from Node::run
- [ ] Add NotifyAccess=main to NODE_UNIT and extend its test
- [ ] Node tests: a stalled renewal restarts, a healthy one is pinged, notify socket, env gating
- [ ] Update the roadmap 3.1, timers, incidents and decisions, plus merge-queue-runner.md and changelog.d
- [ ] Run fmt, clippy -D warnings and tests for the three crates, plus the file size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

Three earlier changes cover parts of this; this plan builds on them without repeating any:

- RUS308 (q871, on main) cuts off a run inside the process once one lease renewal has waited `RENEWAL_STALL` (10 min). The `Watch` in `aura-exec-merge-queue/src/processor/watchdog.rs` keeps that timing. Each step makes its own `Watch` in `step_renewing_every` (`processor/lease.rs`), so nothing outside the step can read it.
- RUS314 (q878, branch `aura/runner-saves-settings-starts-at-boot-rus314`, not on main when I checked) makes the runner machine's node the systemd unit `aura-node.service` (`aura-engine-cloud/src/queue_runner/boot.rs`, `Restart=on-failure`, `RestartSec=5`). When the node starts it runs the runner from the spec it kept (`handlers/cloud/queue_boot.rs`). The hub installs the unit again on every runner start, so a change to the unit text reaches machines that already exist.
- RUS312's item 5, which stops the lease lock being held across the push, has no branch yet. Nothing here depends on it.

So once a renewal hangs, the only recovery today is the in-process cut-off at 10 minutes. That only works while the processor's task is still being polled, and by then the lease has run out.

## How the watchdog works

The lease is the heartbeat. A lease call that started and hasn't returned is the signal. Following RUS308's rule, the time since the last renewal doesn't count, because a slow step or a drain between renewals is healthy.

- **Queue-wide renewal timing.** `Watch` moves from each step into `MergeQueue`'s `Inner` as a field named `renewals`. `step_renewing_every` uses it in place of a local one, and `wait_for_landing` marks its own `own_landing` call with `Renewing::start` too. That way a lease call stuck between steps counts as well. One processor makes one lease call at a time, so the single slot stays correct. RUS308's 10-minute cut-off behaves exactly as before.
- **A public reading.** `MergeQueue::renewal_waited() -> Duration` (written in `watchdog.rs` so `processor.rs` stays under 500 lines) gives how long the lease call under way has waited, or zero if none is. `QueueRunner::renewal_waited()` passes it through.
- **The node's watchdog.** A new module, `aura-node/src/gateway/handlers/cloud/queue_watchdog.rs`, is a directory module with `mod.rs` and `notify.rs`. It is spawned from `Node::run` next to `start_keepalive` through a new `RouterState::start_queue_watchdog`. It runs only on a cloud node started by systemd with notifications allowed (`NOTIFY_SOCKET` set). Elsewhere it does nothing and RUS308's cut-off stays the only guard.
- **Each turn**, every `PING_EVERY` (20 s), it reads the hosted runner with `try_lock` on `state.queue`. A slot that is busy (a start or restart, each with its own time limit) counts as healthy. So does an empty slot. A renewal that has waited less than `RESTART_AFTER` (6 min) is healthy too, and the node sends `WATCHDOG=1`.
- **A stalled renewal** gets an error log naming how long it waited, and the pings stop. The node then calls `QueueRunner::stop()`, wrapped in a 45 s timeout. That call cancels the processor, which drops the stuck push and frees the lease lock, and aborts it after `STOP_WAIT`. The node then exits with status 75 (`STALL_EXIT`). `Restart=on-failure` starts it again 5 s later, and RUS314's boot resume restarts the runner from its kept spec. The spec isn't released, so the lease stays with the same owner.
- **Backstop.** When the watchdog starts, the node itself turns on systemd's watchdog by sending `WATCHDOG_USEC=120000000` (2 min). If the whole process is wedged (a blocked runtime, or a stop that never ends), the pings have already stopped and systemd kills and restarts the node within 2 minutes.

```mermaid
flowchart LR
  T[every 20 s] --> R{renewal pending >= 6 min?}
  R -- no --> P[WATCHDOG=1]
  R -- yes --> S[QueueRunner::stop, at most 45 s] --> X[exit 75] --> Y[systemd restarts the node, boot resume restarts the runner]
  W[process wedged, no pings for 2 min] --> K[systemd kills and restarts it]
```

**Timing.** 6 minutes is longer than one git call's own limit (`GIT_TIMEOUT`, 5 min), so a renewal that git would end by itself is never cut short. It also leaves the restart about 3 to 4 minutes inside the lease's 10-minute ttl, plus the 2-minute skew before another queue may take the lease. The restart costs a stop (30 s at most), `RestartSec=5`, and a runner start (60 s at most). The renewal can only begin pending up to 60 s after the last good renewal, so the restarted runner renews the lease as the same owner before it lapses.

## The systemd unit

`NODE_UNIT` in `queue_runner/boot.rs` gets one line, `NotifyAccess=main`. That makes systemd pass `NOTIFY_SOCKET` and accept messages from the node's own process only, never from the git or cargo processes it starts. The unit deliberately doesn't set `WatchdogSec=`. The node turns the watchdog on at run time with `WATCHDOG_USEC=` (systemd 236 and later; boxd runs 255). So a machine whose aura binary is older than its unit is never killed for pings it doesn't know to send. A newer binary under an older unit gets no `NOTIFY_SOCKET` and keeps today's behavior. RUS314's unit test gains an assertion for the new line, and one that `WatchdogSec=` is absent.

`notify.rs` speaks the systemd notify protocol in about 40 lines with no new dependency. It sends one datagram from an unbound non-blocking `std::os::unix::net::UnixDatagram`, to a path socket, or on Linux to an abstract socket (`@name`, through `SocketAddrExt::from_abstract_name`). It compiles only on Unix; on other platforms `from_env` returns `None`.

## Planned stop, not a crash

A restart for a stalled renewal must not use up the entry's attempts. RUS313 owns that rule (3.3). I've asked RUS313 to make the uncharged put-back cover `QueueRunner::stop()`, including the case where the processor is aborted after `STOP_WAIT`. The watchdog calls exactly that before it exits. If RUS313 names a different hook (for example a stop marker), the watchdog calls it in the same place. If RUS313's change hasn't landed when this ships, the restart works but charges one attempt, as any restart does today. The report will say so.

## Testability

The loop is generic over a small trait in the module, `Watched`, with `renewal_waited()` and an async `stop()`, implemented for `QueueRunner`. It also takes a `Notify` sink trait whose production version is the socket notifier. The core `watch(current, notify, every)` returns `Restart { waited }` after stopping the runner. Only the spawned wrapper calls `std::process::exit(STALL_EXIT)`, the same way `lib.rs` already exits on Ctrl-C.

## Tests

- `aura-exec-merge-queue`, in `processor/lease/tests/stall.rs`, using a test integrator whose `own_landing` never returns once it is told to hang:
  - `a_stuck_lease_renewal_shows_how_long_it_has_waited`: under `MergeQueue::run`, `renewal_waited()` grows past zero and keeps growing.
  - `a_healthy_queue_has_no_renewal_waiting`: with renewals that return, it stays at zero across several turns.
- `aura-node`, in `cloud/tests/queue_watchdog.rs` (added to `tests/mod.rs`), using paused tokio time, a fake `Watched` and a recording notifier:
  - `a_stalled_renewal_stops_the_runner_and_restarts_the_node`: pings first, then once the renewal passes 6 min, `watch` returns `Restart`, the runner was stopped, and no ping follows the stall.
  - `a_healthy_runner_is_pinged_and_never_restarted`: over 30 simulated minutes with renewals under the limit, the timeout elapses with pings about every 20 s and no stop.
  - `no_runner_or_a_busy_slot_counts_as_healthy`.
  - `the_watchdog_is_turned_on_before_the_first_ping`: the first message is `WATCHDOG_USEC=120000000`.
  - `notify_sends_one_datagram_to_the_socket`: a real `UnixDatagram` bound in a tempdir receives the messages.
  - `the_watchdog_only_runs_under_systemd`: there is no notifier without `NOTIFY_SOCKET` (env values passed in, not read from the process env).
- `aura-engine-cloud`: RUS314's unit test asserts `NotifyAccess=main` and no `WatchdogSec=`.

## Branch and landing

Start with `git_start_task`. If `origin/main` doesn't have `queue_runner/boot.rs` yet, merge `origin/aura/runner-saves-settings-starts-at-boot-rus314` into the branch first, since this work changes its unit and its node start. Run `cargo fmt`, then `cargo clippy -p aura-exec-merge-queue -p aura-node -p aura-engine-cloud --all-targets -- -D warnings`, then `cargo test` for each of those crates (from `repos/aura-harness`), then `bash scripts/check_file_size.sh`. No dependency changes, so hakari isn't needed. Ship with `git_ship`.

## Docs

In `docs/merge-queue-roadmap.md`:

- Replace "Still open, the second half" in 3.1 with "Second half, done", describing the watchdog.
- Add `RESTART_AFTER` (6 min) and the systemd watchdog (2 min, pinged every 20 s) to the timer table.
- Add the machine restart to the q824/q844 row of the incidents table.
- Add decisions: the node turns the watchdog on itself, the unit only allows notifications; a stalled renewal is a planned restart (stop, then exit 75); and the 6-minute threshold.

Update the unit section of `docs/merge-queue-runner.md` in the same way, and add `repos/aura-harness/changelog.d/<branch>.md`.

## Decisions

- **Restart the process, not the runner in place.** That is what clears a wedge the in-process cut-off can't reach, and it is what 3.1 asks for. RUS308's 10-minute cut-off stays as the guard on nodes without systemd.
- **Count only a pending lease call, never the time since the last one.** This avoids restart loops on a slow recovery or a drain, which matches RUS308's invariant.
- **Exit 75 after the runner's own stop, not a self-`systemctl restart`.** It needs no sudo or child process. `Restart=on-failure` already restarts any nonzero exit, and a clean `SIGTERM` stop by the hub still stays stopped.
- **Enable the watchdog at run time with `WATCHDOG_USEC=`** rather than putting `WatchdogSec=` in the unit, so an old binary under a new unit is never killed.
