---
name: Finish runner boot proof
overview: Confirm RUS349's two queue entries land on the cloud runner, get aura-queue-8ca31cee onto a build with git_sha and boot times in /health, prove a reboot brings it back from systemd on its own, and record the result under roadmap item 4. Upgrading and rebooting the runner need the user's app, so the plan stops and says exactly what the user must do if that hasn't happened.
created_at: 2026-12-04T15:48:42Z
author: def7482a569f36f6a84fc0f6026121a089d9eeb7a1c129e0d78a42fc46c27c9e
model: claude/claude-opus-5-5
machine: aura-rus362-def7
todos:
- id: watch-entries
  content: 'Wait for PR #507 and #499 entries to land or fail; record q ids, commits, lease owner/epoch'
  status: pending
- id: check-health
  content: Read runner /health; check git_sha >= q964 and boot fields, or mark blocked on user
  status: pending
- id: verify-reboot
  content: 'If rebooted on new build: verify boot times, lease, and a following landing'
  status: pending
- id: record
  content: Start task branch, merge main, add RUS362 paragraph under roadmap item 4 plus changelog.d entry
  status: pending
- id: ship
  content: git_ship and report to COO2 (including exact user steps if blocked)
  status: pending
---

# Finish runner boot proof

Confirm RUS349's two queue entries land on the cloud runner, get aura-queue-8ca31cee onto a build with git_sha and boot times in /health, prove a reboot brings it back from systemd on its own, and record the result under roadmap item 4. Upgrading and rebooting the runner need the user's app, so the plan stops and says exactly what the user must do if that hasn't happened.

## Todos

- [ ] Wait for PR #507 and #499 entries to land or fail; record q ids, commits, lease owner/epoch
- [ ] Read runner /health; check git_sha >= q964 and boot fields, or mark blocked on user
- [ ] If rebooted on new build: verify boot times, lease, and a following landing
- [ ] Start task branch, merge main, add RUS362 paragraph under roadmap item 4 plus changelog.d entry
- [ ] git_ship and report to COO2 (including exact user steps if blocked)

<!-- end of generated header: edit below -->

## Where things stand (15:48Z)

The runner still holds the queue: `refs/aura-queue/lease` reads owner `runner:aura-queue-8ca31cee`, epoch 11, renewed at 15:41:39Z. Its `/health` at `https://aura-queue-8ca31cee.boxd.sh/health` still returns `git_sha: null` and has no `started_at` or `machine_booted_at`, so it is on a build from before q964. The latest landing on main is q985 (`f2cec8b837`, 15:36:49Z), which carries the `Aura-Queue-Entry` trailer.

RUS349's two branches were pushed again at 15:40Z (merged with main) and are queued: PR #507 `aura/runner-landings-keep-tested-by-rus349` and PR #499 `aura/verify-the-queue-runner-came-back-after-rus349`. Neither is on main yet. PR #499 already failed once at 15:27Z with a cut-off `fenced push to origin` error, which is the bare `[remote rejected]` that #507 fixes. The runner's old build doesn't have that fix, so either entry can fail the same way again.

RUS349's own reboot findings live only on the #507 branch, in item 4 of `repos/aura-harness/docs/merge-queue-roadmap.md`. My record goes right after them, so I edit only after #507 lands, to avoid a merge conflict on the same lines.

## What only the user can do

Only the app's supervisor upgrades the runner. It recycles the runner onto the hub's cloud build when the queue is idle, and it tries each hub build once. Rebooting the runner's machine also needs the hub's boxd key. This machine has no boxd tool for other VMs, and the runner's node routes need the hub's token. So I can't upgrade or reboot the runner myself. Agents get no tool to drive the user's app, and I will not try to get around that.

If `/health` still has a `null` `git_sha` when phase 1 ends, I stop there and the report names these steps for the user:

1. Rebuild the app on main after #507 lands, so the runner also gets the bare-refusal retry. Any commit at or after q964 is enough to prove the boot start.
2. Keep the app open until the HOST tab's MERGE QUEUE RUNNER row shows the runner on this app's build, then quit the app.
3. With the queue idle, reboot `aura-queue-8ca31cee` once and note the time.

## Phase 1: confirm the two RUS349 entries

- Poll `origin/main` and the two PRs (`gh pr view 507/499 --json state,comments`) until each one lands or fails.
- For each landing, record its q id, merge commit and time from the `Aura-Queue-Entry` trailer. Read the lease before and after (`git fetch origin +refs/aura-queue/lease:...`, then `git cat-file -p`) to confirm the owner is still `runner:aura-queue-8ca31cee` and to note the epoch. If the epoch hasn't moved, no other queue held the lease in between.
- If either entry fails again, quote the PR comment. Its branch belongs to RUS349, so I report it to COO2 and don't push it.

## Phase 2: check the upgrade and the reboot

- Read `/health` again. If `git_sha` is set, check it is an ancestor of `origin/main` at or after q964 with `git merge-base --is-ancestor`, and record `build`, `started_at` and `machine_booted_at`.
- If the user has rebooted since then, check four things. Both times are later than when the reboot was asked for, and about a minute apart. The lease stays `runner:aura-queue-8ca31cee` at the same epoch. The next landing has the trailer and lands with nobody pressing anything. Together these show the node came back from systemd at boot (`aura-node.service`, `merge-queue-runner.md` §3).
- If there is still no `git_sha`, phase 2 is blocked on the user steps above. I write down what I saw and go on to phase 3 with a partial record.

## Phase 3: record and ship

- Call `git_start_task` and merge `origin/main` after #507 lands.
- Add a paragraph under item 4 in `repos/aura-harness/docs/merge-queue-roadmap.md`, after RUS349's, titled **Reboot check, third try (RUS362)**. It gives the q ids and the lease epoch from phase 1, the `/health` readings with UTC times, and one of two outcomes: proved, with the timestamps, or still blocked, with the exact user steps.
- Add `repos/aura-harness/changelog.d/finish-runner-boot-proof-rus362.md` with a one-line note.
- Ship with `git_ship`. This is a docs-only change, so no cargo run is needed. Then report to COO2.

## Decisions

- If #507 doesn't land, I still ship the record, appended to item 4 as it is on main, and say that RUS349's paragraph is still pending.
- I don't wait in a loop for the user to act. The proof is either already done when I check, or the report says exactly what is left.
