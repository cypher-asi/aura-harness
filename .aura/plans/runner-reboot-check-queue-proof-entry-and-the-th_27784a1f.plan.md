---
name: Runner reboot check, queue proof entry, and the "this computer" label
overview: 'Show from outside what the runner did after the reboot, send one harmless doc fix through the queue to prove it runs on the runner, and fix the hub''s mirror so landings the runner made stop reading "tested_on: this computer".'
created_at: 2026-12-04T15:22:09Z
author: fd07ceb84fd8d96b48460e362480d88477f5ad5d8f7d8b264e3aa9e82f4b4ea5
model: claude/claude-opus-5-5
machine: aura-rus349-fd07
todos:
- id: lease-before
  content: Record the lease and /health before shipping
  status: pending
- id: doc-fix
  content: Fix QueueRunner::stop -> stop_for_trouble in roadmap §3.1, add changelog, git_ship
  status: pending
- id: mirror-fix
  content: 'New branch: keep tested_by on finished mirrored runs; clear it in start() and requeue'
  status: pending
- id: tests
  content: Update mirror and runner_landed tests, add requeue and tested_on tests
  status: pending
- id: checks
  content: cargo test, clippy, fmt, file size check
  status: pending
- id: record
  content: Write the RUS349 reboot-check findings under item 4, changelog, git_ship
  status: pending
- id: verify-landing
  content: 'On the queue report: confirm trailer, lease owner/epoch at landing, then report to COO2'
  status: pending
---

# Runner reboot check, queue proof entry, and the "this computer" label

Show from outside what the runner did after the reboot, send one harmless doc fix through the queue to prove it runs on the runner, and fix the hub's mirror so landings the runner made stop reading "tested_on: this computer".

## Todos

- [ ] Record the lease and /health before shipping
- [ ] Fix QueueRunner::stop -> stop_for_trouble in roadmap §3.1, add changelog, git_ship
- [ ] New branch: keep tested_by on finished mirrored runs; clear it in start() and requeue
- [ ] Update mirror and runner_landed tests, add requeue and tested_on tests
- [ ] cargo test, clippy, fmt, file size check
- [ ] Write the RUS349 reboot-check findings under item 4, changelog, git_ship
- [ ] On the queue report: confirm trailer, lease owner/epoch at landing, then report to COO2

<!-- end of generated header: edit below -->

## What I found while planning

These are read-only checks made at 15:17 UTC, with main at `ffb803bc`.

- **The runner answers and holds a live lease that it keeps renewing.** `refs/aura-queue/lease` moved from `e23e5638` to `04eff117` between two reads a few seconds apart. Its record is `owner: runner:aura-queue-8ca31cee`, `epoch: 11`, `expires_at 15:27:28Z`, so it was renewed at 15:17:29. Epoch 11 is the same epoch RUS317 saw at 04:45Z. Taking a lease under a different owner always increments the epoch (`lease.rs` `next_epoch`), so no other queue (the hub included) has held the lease since then.
- **The runner is not on the current build.** Its `/health` returns `git_sha: null` and has none of `build`, `started_at`, `uptime_secs` or `machine_booted_at`. Those fields arrived with q964 (`566c4d77`), so its binary was built before q964. Landings q963 to q977 do carry the `Aura-Queue-Entry` trailer and the deterministic merge date (all dated 07:29:49, the committer time of the later parent `b7dc6958`), and q962 has neither. So the build is between q888 and q963. The app's supervisor last upgraded it between the q962 and q963 landings. The user's app on `ffb803bc` has not upgraded it yet, because only the app's supervisor upgrades the runner (`UPGRADE_EVERY`, 6 h), and the app was closed.
- **Whether the node started at boot by itself cannot be proven from outside on this build.** Proving it needs `machine_booted_at` and `started_at`, which this build doesn't report. The node routes return 401 without the hub's token. What can be shown: the runner is alive, it is the same owner at the same epoch, and it renews every minute. The build it runs includes item 4's boot start (q885), and the hub enabled `aura-node.service` (`queue_runner/boot.rs`) when it started that build. So this reboot was the first boot under the unit. The test entry below shows that it processes entries.
- **"tested_on: this computer" is a labeling bug, not landings on the user's computer.** `tested_on` (`aura-app` `factory/view.rs`) returns "this computer" when `tested_by` is `None` and `started_at` is set. The hub's mirror (`aura-exec-merge-queue` `state/mirror.rs`, `as_mirrored`, `add_mirrored`, `finish_landed_mirror`) sets `tested_by` only while an entry is running and clears it once the runner reports the entry finished. As a result, every landing the runner makes reads as "this computer" after it ends. The lease evidence above rules out a local landing: the hub's processor can only push main fenced on the lease, and the lease never left `runner:aura-queue-8ca31cee` at epoch 11.

## Step 1: prove it end to end with a harmless doc fix

I'll use the current branch `aura/verify-the-queue-runner-came-back-after-rus349` for this. The roadmap §3.1 "Second half" says the watchdog stops the runner with `QueueRunner::stop`. The code (`aura-node` `queue_watchdog/mod.rs:93`) and the same section a few lines further down both say `QueueRunner::stop_for_trouble`. I'll correct that one name in `repos/aura-harness/docs/merge-queue-roadmap.md` and add `repos/aura-harness/changelog.d/verify-the-queue-runner-came-back-after-rus349.md`.

Before shipping I'll record the lease (sha, owner, epoch, expiry), then call `git_ship` and note the entry id it reports. After the queue's report arrives I'll check two things. First, the landing commit carries the trailer with that id. Second, the lease is still `runner:aura-queue-8ca31cee`, epoch 11, renewed around the landing time (the landing push renews the lease in the same atomic push). Together these mean the entry was tested and landed on the runner machine. I won't poll GitHub for PR status.

## Step 2: make finished runner runs name the runner

I'll do this on a fresh branch from `git_start_task`, in `repos/aura-harness/crates/exec/aura-exec-merge-queue`.

- In `state/mirror.rs`, `as_mirrored` and `add_mirrored` will set `tested_by` to the owner for any entry that ran there: one that is running, or one that finished with a `started_at`. `finish_landed_mirror` will keep `tested_by` instead of clearing it. `wait_again` still clears it, because an entry put back to wait has no run.
- In `state.rs`, `start()` will clear `tested_by`, so a run this queue starts is always its own. This covers the hub landing a once-mirrored entry after a hand-back.
- In `state/actions.rs`, `requeue` will clear `tested_by`, because a requeued entry waits again.
- I'll update the doc comment on `MergeEntry::tested_by` in `entry.rs` ("who tests or tested it, when another queue does") and on `tested_on` in `aura-app` `factory/view.rs`. The view logic itself doesn't change.

Every other reader of `tested_by` already requires `status == Running` (`processor/landed.rs`, `runner/link.rs`, `state/naming.rs`, `state/stop.rs`, `recover`, `waiting.rs`), so behavior doesn't change for queued or running entries. Entries already in the hub's file before the fix keep their old label. A finished entry is never re-mirrored, so the label corrects itself as those entries age out. I'm not adding a backfill.

Tests:
- Update `mirror/tests.rs` `the_runners_run_shows_as_testing_under_the_runners_id` so the landed entry keeps `Some(OWNER)`. It fails on the old code.
- Update `a_mirrored_run_on_the_target_is_finished_with_the_commit_that_landed_it`, and the same assertion in `tests/it/runner_landed.rs`.
- Add a test that a runner failure, once requeued and claimed by the hub, is the hub's own run (`tested_by` is `None`).
- Add a test in `aura-app` that `tested_on` names the machine for a finished mirrored entry.
- Run `cargo test -p aura-exec-merge-queue`, the `aura-app` tests for `coordinator_view` and `factory`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt`, and `bash scripts/check_file_size.sh`.

## Step 3: record the findings next to item 4

In the same branch I'll add a short "Reboot check, second try (RUS349)" paragraph under item 4 in `docs/merge-queue-roadmap.md`. It will cover the evidence above, step 1's entry id and where it ran, the "this computer" cause and its fix, and what remains to prove the boot start. That last part is: the runner on a build at or after q964 (the app's supervisor upgrades it on its next poll while the app is open, and the upgrade is overdue now), then one reboot while idle, then `machine_booted_at` and `started_at` read from `/health`. I'll add a changelog entry for the fix, then `git_ship`.

## Decisions

- **No on-machine self-upgrade now.** A runner upgrading itself while the app is closed is roadmap §3.2 (the queue as its own service). That is too large for this task, and nothing showed that the runner failed to come back.
- **No backfill of old labels.** Inferring after the fact where an old entry ran is guesswork. New landings are labeled correctly.
- **Proof of the boot start is deferred to the q964+ runner.** No code change can make the current runner's `/health` report boot times.
