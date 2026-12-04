---
name: 'Merge queue stall at q857: diagnosis and a heal keyed on the landing lease'
overview: 'Explain why q857 never starts: the cloud runner hung inside q844''s landing push and the hub''s heal never handed the queue back. Then make the hub''s heal read the landing lease, so a runner that answers polls but has stopped renewing its lease is restarted and, if needed, handed back without the user doing anything.'
created_at: 2026-12-04T02:16:09Z
author: 4e6d5d5e25c5697b43fb0f95d19c07b813bdd01045b32e2f6d0b4cd03b9b008c
model: claude/claude-opus-5-5
machine: aura-eng22-4e6d
todos:
- id: start
  content: 'git_start_task: lease-aware merge queue heal'
  status: pending
- id: lease-seen
  content: 'Record the last lease read in RemoteLease (lease/seen.rs: SeenLease, seen(), is_dead)'
  status: pending
- id: heal-lease
  content: 'heal.rs: lease_dead and has_work in Look, DEAD_FOR and DEAD_HAND_BACK_AFTER rules, moved counts only started entries'
  status: pending
- id: heal-restart
  content: Move the restart line from runner.rs into heal_restart; a failed in-place restart hands back
  status: pending
- id: tests
  content: Unit tests in heal.rs and lease tests in tests/it/lease.rs
  status: pending
- id: docs
  content: Update docs/merge-queue-runner.md §6 and §10, add changelog.d entry
  status: pending
- id: verify
  content: Run fmt, clippy, tests for both crates and check_file_size.sh
  status: pending
- id: ship
  content: git_ship, then report the cause, evidence and recovery path to COO2
  status: pending
---

# Merge queue stall at q857: diagnosis and a heal keyed on the landing lease

Explain why q857 never starts: the cloud runner hung inside q844's landing push and the hub's heal never handed the queue back. Then make the hub's heal read the landing lease, so a runner that answers polls but has stopped renewing its lease is restarted and, if needed, handed back without the user doing anything.

## Todos

- [ ] git_start_task: lease-aware merge queue heal
- [ ] Record the last lease read in RemoteLease (lease/seen.rs: SeenLease, seen(), is_dead)
- [ ] heal.rs: lease_dead and has_work in Look, DEAD_FOR and DEAD_HAND_BACK_AFTER rules, moved counts only started entries
- [ ] Move the restart line from runner.rs into heal_restart; a failed in-place restart hands back
- [ ] Unit tests in heal.rs and lease tests in tests/it/lease.rs
- [ ] Update docs/merge-queue-runner.md §6 and §10, add changelog.d entry
- [ ] Run fmt, clippy, tests for both crates and check_file_size.sh
- [ ] git_ship, then report the cause, evidence and recovery path to COO2

<!-- end of generated header: edit below -->

## What the evidence shows

I checked GitHub's refs directly (read-only `git ls-remote` and a fetch of the lease ref) and read the queue code in `crates/exec/aura-exec-merge-queue` and `crates/surface/aura-app/src/event_loop/factory/runner`. I can't reach the runner machine's logs or the hub's queue file from this agent machine. So the cause comes from the refs plus the code, and one part, why the heal never fired, still needs the hub's log to confirm.

- **The lease stopped at q844's landing push.** `refs/aura-queue/lease` is commit 761d2753, written at 01:28:32Z. Its record is `{"owner":"runner:aura-queue-8ca31cee","epoch":9,"expires_at":"2026-12-04T01:38:32Z"}`. That is the renewal carried by the atomic fenced push that moved main to 2155b158 (q844). Nothing has written the lease since, and it is now more than 40 minutes later. A runner whose processor is looping renews at least once a minute, even when idle. A hub that took over would have written epoch 10. A Stop or hand-back would have released it with a 1970 expiry. None of that happened.
- **q844's run never got past `land()`.** Its branch `aura/replace-sleep-polling-thumbnail-waits-rus295` is still on origin, at 2155b158. The single-entry PR path (`integrate/pull_request.rs` `merge_pr`) deletes the branch right after `land` returns, and the branches of q840, q841 and q842 are gone. So the runner's processor hung inside the fenced push, or died in it, after GitHub had already taken the push. These are q824's symptoms from 2026-12-03 exactly: main and the lease moved, the branch wasn't deleted, and the entry stayed under test until the hub settled it 23 s later ("the cloud runner never reported it").
- **The runner probably runs a build from before the fix.** The fix for that hang (`step_renewing_every`), the `POST /v1/queue/restart` route and `settle_landed_runs` all landed together in q854 at 00:10Z. The hub clearly has q854, because it settled q844. But `hub/queue_runner.rs` gives a runner that is "found running" the hub's build only when it next sleeps, and this runner has been busy all evening. So it most likely still has the q824 deadlock, and its node answers the restart route with a 404.
- **q857's detail is old.** "queued again; the next runs on its own" is what `processor/batch.rs` writes when a batch ends as `BatchOutcome::Single`. It was written just before q844 ran on its own: the batch put q857 back, and q844 then ran alone and landed. Nothing has run since.
- **No processor anywhere is landing.** The hub's gate is shut (`without_fallback`), so its gated claim sees the expired lease and answers `Standby`. The runner's processor is stuck. Nothing else takes leases.

## Why the self-heal didn't clear it

The app's heal (`runner/heal.rs`) should have restarted the runner after 5 minutes of work waiting with nothing moving, then handed the queue back 10 minutes later. A hand-back opens the gate, so the hub would have taken the lease at epoch 10. That didn't happen, and the code shows two weak spots:

- **The clock resets on finishes that aren't progress.** `Look.moved` is the newest `started_at` or `finished_at` on the page. An entry cancelled or superseded while it waited, which never ran, still sets `finished_at` and starts the count over. Ids q860 and q861 are missing from the six waiting entries, so entries are finishing without running, and pushes keep arriving during the stall. Each such finish restarts the 15-minute count.
- **A restart on an old node can't do anything.** When `restart_in_place` gets a 404, `run()` falls back to `try_start`. A start of the same spec only reconnects to the stuck runner, and it can block the poll loop for a long time, since the clone step alone has a 20-minute timeout. Meanwhile no hand-back happens.

The hub's log will show which one it was (lines with "The merge queue lands nothing while merges wait" or "Could not restart the merge queue runner in place"). I'll ask COO2 for those lines in the report. The fix below covers both.

## What clears it now

Stopping the runner (the HOST tab's Stop, or `/cloud stop-runner`) still clears it right away. The user doesn't want to, and from an agent machine there is nothing safe to do instead. The runner's node token belongs to the hub. Writing the lease ref by hand wouldn't help, because no willing processor is waiting to claim it. Cancelling or requeueing entries is ruled out.

The one path that needs no user action is the existing heal running to the end. If no entry finishes without running for 15 minutes, the heal hands the queue back and the hub lands q857 on the user's machine. So the advice to COO2 is: don't cancel, requeue or supersede anything in the meantime. If that still doesn't move it, the user's Stop is the only lever left today.

## The fix: a heal that reads the lease

The lease on the remote is the one signal that shows whether anyone is landing: a landing runner renews it every minute. The hub's gated processor already reads it every 15 s, in `wait_for_landing`, which calls `RemoteLease::claim`. So the fix keeps what the last read found and lets the heal act on it.

- In `crates/exec/aura-exec-merge-queue/src/lease.rs`, `read()` records the last lease it found (owner, expiry, and the time it was read by the lease's clock) in a new `seen` field. A new `lease/seen.rs` holds `SeenLease` and `RemoteLease::seen()`, plus `is_dead(now)`: the lease expired more than the skew ago, and the read is less than 2 minutes old. A stale read counts as unknown. `lease.rs` is at 485 lines, so it gets only the field and one call.
- In `runner/heal.rs`, `Look` gains `lease_dead` (from `self.lease.seen()`) and `has_work` (entries queued or running, a mirrored run included). There is a new rule for a runner that answers polls: once the lease has looked dead for `DEAD_FOR` (3 minutes) while there is work, restart the runner in place. If the restart call fails (a 404 from an old node, or any other error), hand back on the next look. If the restart worked but the lease is still dead `DEAD_HAND_BACK_AFTER` (5 minutes) later, hand back. While the lease is dead, entry timestamps don't reset anything.
- The timestamp rule stays for a runner whose lease is live but whose queue doesn't move, and for a runner that doesn't answer. Waking a hibernated runner can take minutes, so the lease rule never applies to one that doesn't answer. `moved` now counts `finished_at` only for entries that started, so cancelled and superseded waiting entries no longer reset the count.
- `runner.rs` is at 479 lines. Its one restart line moves into a heal method, `heal_restart`, which records a failed in-place restart in `Heal` and returns whether to start the runner as before. A failed in-place restart while the lease is dead no longer falls back to `try_start`, because a start can't replace a stuck runner.
- The hand-back is still `stop_because(HANDED_BACK)`: release, then hibernate. The runner's next wake then installs the hub's build, which is what finally gets old runners onto the fixed code. One landing owner is kept throughout: the hub takes the lease only through the gate's compare-and-swap, after the runner's lease expired, and a stuck runner's fenced push is rejected.
- Docs: §6 (hand-off table) and §10 (failure cases) of `docs/merge-queue-runner.md` get the lease rule and this incident (q844 to q857, 2026-12-04). A changelog entry goes in `repos/aura-harness/changelog.d/<branch>.md`.

## Tests

- Unit tests in `heal.rs`: a dead lease with work restarts after `DEAD_FOR`, and hands back after `DEAD_HAND_BACK_AFTER`. A failed restart hands back on the next look. Finishes of entries that never started don't reset the count. A live lease keeps the 5- and 15-minute timing. A runner that doesn't answer never uses the lease rule.
- Tests for `seen()` and `is_dead` against a bare origin in `tests/it/lease.rs`: a gated claim that answers `Standby` still records the runner's expired lease, a stale read isn't dead, and a released lease is dead only once it has been seen that way for long enough.
- Commands: `cargo fmt`, `cargo clippy -p aura-exec-merge-queue -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue`, `cargo test -p aura-app heal`, and `bash scripts/check_file_size.sh`, all run from `repos/aura-harness`.

## How the fix reaches main

It ships with `git_ship` into the same merge queue, so it waits behind q857 to q864 until the queue moves. That happens either when the current heal hands back and the hub lands locally, or when the user presses Stop. Nobody else may move main. Even after it lands, the fix only protects the user once their hub app runs a build that includes it. It doesn't unstick today's stall by itself. It stops the next one from needing anyone.

## Decisions

- **The heal acts on the lease only for a runner that answers polls.** A runner that doesn't answer keeps the slower timing, so a normal wake from hibernation is never handed back.
- **A dead lease means expired past the skew, seen that way for 3 minutes in a row, and read within the last 2 minutes.** A lease the hub just released gets the same 3-minute grace before anything acts on it.
- **Out of scope:** a watchdog inside the runner itself, a time bound on `try_start`, and updating a busy runner's build without waiting for it to sleep. All three are listed in the report as follow-ups.
