---
name: Queue stuck on a landing the hub never recorded
overview: Explain why q824 stays "testing on the cloud runner" after the runner landed it, tell the coordinator what the user must do now, and fix the hub so that a mirrored run whose head is already on main is marked merged with the commit that landed it, and the queue moves on.
created_at: 2026-12-03T22:01:16Z
author: 74bebef63dc9a4027ae82c5a49f824f7c58bbd172421115c77e7fab4104f6ef2
model: claude/claude-opus-5-5
machine: aura-rus300-74be
todos:
- id: git-helper
  content: Add git::landing_commit (rev-list --first-parent --ancestry-path)
  status: pending
- id: state-finish
  content: Add QueueState::finish_landed_mirror in state/mirror.rs + unit test
  status: pending
- id: processor-settle
  content: 'Add processor/landed.rs: MergeQueue::settle_landed_runs with tip memo'
  status: pending
- id: link-call
  content: Call settle_landed from RunnerLink::poll (answered and missed paths)
  status: pending
- id: it-test
  content: Add tests/it/runner_landed.rs wedged-runner test (fails without fix)
  status: pending
- id: docs
  content: Update merge-queue-runner.md §4/§6, mirror.rs invariants, changelog.d entry
  status: pending
- id: verify-ship
  content: fmt, clippy, tests, file-size check; git_ship; report to COO2
  status: pending
---

# Queue stuck on a landing the hub never recorded

Explain why q824 stays "testing on the cloud runner" after the runner landed it, tell the coordinator what the user must do now, and fix the hub so that a mirrored run whose head is already on main is marked merged with the commit that landed it, and the queue moves on.

## Todos

- [ ] Add git::landing_commit (rev-list --first-parent --ancestry-path)
- [ ] Add QueueState::finish_landed_mirror in state/mirror.rs + unit test
- [ ] Add processor/landed.rs: MergeQueue::settle_landed_runs with tip memo
- [ ] Call settle_landed from RunnerLink::poll (answered and missed paths)
- [ ] Add tests/it/runner_landed.rs wedged-runner test (fails without fix)
- [ ] Update merge-queue-runner.md §4/§6, mirror.rs invariants, changelog.d entry
- [ ] fmt, clippy, tests, file-size check; git_ship; report to COO2

<!-- end of generated header: edit below -->

## What happened to q824

Facts from origin and GitHub, checked at 21:54 UTC:

- The runner landed q824 under its own id q36 at 21:20:33. The lease ref `refs/aura-queue/lease` points at a commit from that second: owner `runner:aura-queue-8ca31cee`, epoch 7, `expires_at` 21:30:33. That record is the renewal `RemoteLease::push_fenced` writes in the same atomic push that moved main to 299aab1d. GitHub marked PR #436 merged 7 s later.
- The lease has not been written since. A live runner processor claims (renews) the lease at every loop pass and every 60 s during a run (`wait_for_landing`, `step_renewing`). So the runner's processor has made no progress since that push.
- Branch `aura/consistent-ui-components-rus277` is still on origin at 299aab1d. Every other branch the runner landed today was deleted. `merge_pr` deletes the branch right after `land`, and only then returns `Merged`. So the run stopped between the push and the point where it saved q36 as merged.

On the hub's side there are two gaps, and each one lets this stall last forever:

1. **Nothing on the hub ever checks a mirrored run against the target.** `QueueState::mirror` takes the runner's record as the truth. A run the runner reports as running (`tested_by`) stays running on the hub until the runner reports it finished or stops reporting it. `recover` skips such runs. Only the hub's own claim takes them back, and the hub never claims while its gate is shut.
2. **The self-heal never fires while a run is reported.** In `aura-app/.../runner/heal.rs`, `waiting()` counts a queue as stuck only when entries are queued and none runs while the runner answers. A runner that keeps answering with q36 "running" therefore never gets restarted or handed back. If the runner had stopped answering, the hand-back would have kicked in by about 21:36 and the hub would have landed q824 as "landed already". So the runner still answers polls with q36 running.

The q36/q824 numbering is not the cause. The mirror matched the two by branch and head (`match_of`, same push): the hub's q824 shows the runner's start time, 21:15:34. The ids differ because the runner's copy was queued under its own id before the hub's name reached it, and `match_ids` renames only waiting entries.

The one thing I can't see from here is why the runner's processor stopped after the push. A process kill, a frozen machine, or a queue file it can't write would all leave exactly this trace. The runner node's log for 21:20:30 to 21:21 on `aura-queue-8ca31cee` would show it. Look for a missing "Merge ended" line and for any "Deleted the merged branch" or error line. The fix below doesn't depend on that cause.

## What the user must do now (goal 1)

I could not reach COO2 with `send_to_agent` (COO2 isn't in my reachable list), so this goes in the plan summary and the final report.

- The user presses **Stop** on the merge queue runner's row in the HOST tab, or types `/cloud stop-runner`. That releases the runner, opens the hub's gate and hibernates the machine. The runner's lease expired at 21:30:33, so the hub takes it on its next pass (about 15 s).
- The hub's claim puts the mirrored q824 back to wait (`take_back_mirrored_runs`) and runs it. `attempt_pr` finds the branch tip 299aab1d already on main and finishes it as Merged ("landed already"). The 17 entries behind it then land from the user's computer. Nothing is lost, because the hub's queue file journals every entry.
- Restarting the app alone won't help. The hub reconnects to the same runner, and `POST /v1/queue/start` answers with the same stuck page when the runner process is still up. After the Stop, an app restart starts the runner again (docs §6 table). That is worth doing once this fix is in the user's build.

## The fix: the hub settles a mirrored run that already landed

On each poll, the hub checks the runs it only mirrors. A run whose head the target already holds, and which the runner still reports as running on the next poll, is finished on the hub as merged. It is recorded with the commit that brought it onto the target and announced like any finish. The poll gap gives a healthy runner time to report its own finish. Once the hub has no run, the existing heal sees "queued, none running", restarts the runner and hands the queue back if it still lands nothing. So the queue moves on either way.

Changes, all in `repos/aura-harness/crates/exec/aura-exec-merge-queue` except the docs:

- `src/git.rs`: add `pub(crate) async fn landing_commit(top, head, tip, timeout) -> Option<String>`. It runs `git rev-list --first-parent --ancestry-path <head>..<tip>` and returns the last line, which is the first-parent commit that brought `head` in. When the list is empty (a fast-forward), it returns `head`; on error, `None`. Checked by hand on this repo: for 0c49801e..21a0dff4 it gives 299aab1d.
- `src/state/mirror.rs`: add `pub fn finish_landed_mirror(&mut self, id, head, merged, note, now) -> Option<MergeEntry>`. It finishes only an entry that is still Running with `tested_by` set and the same head. It clears `tested_by` and goes through `finish` with `RunOutcome::Merged`, so failures this entry fixed are marked superseded as usual. Also amend the module invariant: the hub never finishes a mirrored run, except one whose head the target holds.
- `src/processor/landed.rs` (new, `mod landed;` in `processor.rs`): add `pub async fn settle_landed_runs(&self) -> Result<Vec<MergeEntry>, QueueError>` on `MergeQueue`, with a small memo in `Inner` (`landed: std::sync::Mutex<LandedMemo>` holding the last target tip checked and the runs seen landed at it, each with its landing commit). Each call does this:
  - With no mirrored runs, it clears the memo and returns.
  - It finishes each mirrored run that an earlier call saw landed, with note `landed on <target> as <sha>; the cloud runner never reported it`, and announces `QueueEvent::Finished`.
  - It reads the target's tip (`Integrator::target_tip`, which is just an `ls-remote`). Only when the tip differs from the memo's does it ask `Integrator::landed` for each remaining mirrored run, then `git::landing_commit`, falling back to the tip. Each call is bounded by the existing `LANDED_CHECK` timeout. While the runner tests, polls therefore cost one `ls-remote`, and a fetch only when main moved.
- `src/runner/link.rs`: in `poll`, call a private `settle_landed()` after the mirror on the answered path and on the missed path, but not on Stopped or hand-back. It logs a save error at `warn` and logs `info` with entry and commit for each run it settles. Extend the module invariants with one line. The file stays under 500 lines.
- `docs/merge-queue-runner.md`: in §4 item 2, say that the hub finishes a mirrored run itself once its head is on the target and the runner reports it running on the next poll too. Add a row to the §6 failure table: "Runner landed but never reported it".
- `repos/aura-harness/changelog.d/queue-stuck-on-a-landing-it-never-record-rus300.md`.

There is no overlap with RUS299's branches, which touch `lease.rs`, `lease/stale.rs`, `tests/it/lease.rs` and the batch config. This builds off main on the current task branch `aura/queue-stuck-on-a-landing-it-never-record-rus300`, which already sits at main's 21a0dff4. Run `git_start_task` only if that branch turns out not to be fresh.

## Tests

- **Integration test**, failing without the fix: `tests/it/runner_landed.rs`, plus `mod runner_landed;` in `tests/it/main.rs`. It uses a wedged runner: a `RunnerApi` over a `QueueState` that claims the entry and never finishes it. The hub is built as in `runner_link::hub`: a clone of the world's origin, a `GitIntegrator` with `QueueConfig::unchecked("main")`, and a gated lease. The test steps:
  - The agent pushes `aura/a`, `link.forward` queues it, and the wedged runner claims it.
  - Two polls leave the hub's entry Running with `tested_by` set, because its head isn't on main.
  - From `world.agent`, merge `aura/a` into origin's main with `--no-ff`, then push one more commit to main so the tip isn't the merge.
  - Poll twice.
  - Assert that the hub's entry is Merged, that `merged` is the merge commit and not the tip, that `tested_by` is `None`, that the detail says the runner never reported it, and that a `QueueEvent::Finished` was announced. A third poll, with the runner still reporting it running, leaves it Merged.
- **Unit test** in `src/state/mirror/tests.rs`: `finish_landed_mirror` finishes a mirrored run with the given commit and clears `tested_by`. It returns `None` and changes nothing for the hub's own run (`tested_by` none), for a different head, or for an entry already finished.
- Existing tests that use `Never` integrators get `None` from `target_tip`, so their behaviour is unchanged.

From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and `bash scripts/check_file_size.sh`, then `git_ship`.

## Decisions

- **Settle on the hub, not on the runner.** The hub's queue is the record the agents and the QUEUE tab read, and the hub is the side that stayed healthy here. A runner that recovers later re-runs q36 and finds it "landed already", which agrees with the hub.
- **Wait one poll before settling.** This keeps the runner's own record, with its PR number and check note, in the normal case. It costs at most one more poll (15 s) when the runner is wedged.
- **Record the landing commit, not the tip.** The merge that brought the head in is the useful sha for notices and history. The tip is the fallback.
- **The heal timing doesn't change.** After the settle, the existing heal restarts the runner after 5 minutes and hands back after 15. Making the heal's "restart" really restart a wedged runner process is a follow-up, not part of this fix.

## Report

The final report to COO2 will give the cause as above, the user action (Stop on the runner's HOST row, or `/cloud stop-runner`), the shipped fix and tests, and the follow-up: pull the runner node's log for 21:20:30 to 21:21 to see why its processor stopped after the push.
