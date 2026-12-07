---
name: 'Merge queue: cope with outside pushes to main'
overview: Make the merge queue settle entries that landed or vanished outside it right after each batch fetch, survive a missing branch in a batch fetch, and treat a main that moves mid-run as nobody's fault, so a push to main the queue didn't make never fails batches, blames entries or drops the queue to one entry at a time.
created_at: 2026-12-06T05:29:31Z
author: fd0823053988bc866c86cd406abc9d675a70ee4f0c4d9bece75181944920d536
model: claude/claude-opus-5-5
machine: aura-rus596-fd08
todos:
- id: fetch
  content: 'Robust fetch_batch in integrate/batch/fetch.rs: ls-remote on a missing branch, refetch the rest, delete stale batch refs'
  status: pending
- id: forge
  content: Forge::merged_pr (default None), GhForge impl, FakeForge impl plus squash_merge helper
  status: pending
- id: outside
  content: integrate/outside.rs settled_outside with the memo; call it in attempt_batch; merged_pr in landed_and_gone
  status: pending
- id: outcomes
  content: BatchOutcome::Settled and Moved, RunOutcome::Requeued, Planner moved streak, prs_ready as Moved, run.rs requeue
  status: pending
- id: processor
  content: Processor handling of Settled/Moved/Requeued, state put_back, RunCause::Outside and attribution
  status: pending
- id: tests
  content: 'tests/it/outside_pushes.rs: ghost, deleted branch, PR merged (button and squash), main moves mid-run (batch, lease, single, brings an entry) plus unit tests'
  status: pending
- id: docs
  content: Docs §7/§10 and changelog entry
  status: pending
- id: verify-ship
  content: fmt, clippy, crate tests, file-size check, then git_ship
  status: pending
---

# Merge queue: cope with outside pushes to main

Make the merge queue settle entries that landed or vanished outside it right after each batch fetch, survive a missing branch in a batch fetch, and treat a main that moves mid-run as nobody's fault, so a push to main the queue didn't make never fails batches, blames entries or drops the queue to one entry at a time.

## Todos

- [ ] Robust fetch_batch in integrate/batch/fetch.rs: ls-remote on a missing branch, refetch the rest, delete stale batch refs
- [ ] Forge::merged_pr (default None), GhForge impl, FakeForge impl plus squash_merge helper
- [ ] integrate/outside.rs settled_outside with the memo; call it in attempt_batch; merged_pr in landed_and_gone
- [ ] BatchOutcome::Settled and Moved, RunOutcome::Requeued, Planner moved streak, prs_ready as Moved, run.rs requeue
- [ ] Processor handling of Settled/Moved/Requeued, state put_back, RunCause::Outside and attribution
- [ ] tests/it/outside_pushes.rs: ghost, deleted branch, PR merged (button and squash), main moves mid-run (batch, lease, single, brings an entry) plus unit tests
- [ ] Docs §7/§10 and changelog entry
- [ ] fmt, clippy, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## What breaks today

All of this lives in `repos/aura-harness/crates/exec/aura-exec-merge-queue`. The repo runs `batch = 4` with the default pipeline and leaves, so the cloud runner's steps go through `Processor::process_step` → `GitIntegrator::land_batch` → `attempt_batch`.

I traced five ways a push to main from outside the queue hurts it:

- **Ghosts fail every batch.** `fetch_batch` (`src/integrate/batch.rs`) fetches the target and every entry's branch in one `git fetch`. One deleted branch makes git reject the whole fetch, `try_batch` turns that `Stop::Fail` into `BatchOutcome::Single`, and the planner runs one entry alone. That is the 03:47Z to 04:13Z loop. Only the single path's `landed_and_gone` (`src/integrate/run.rs`) ever cleared a ghost.
- **An entry already on main cuts the chain.** `link` returns `None` when `on_target` holds, `chain` stops there, and a batch shorter than 2 becomes `Single` too.
- **A main that keeps moving drops batches to singles.** After `LAND_ATTEMPTS` (3) `Stop::Moved` retries, `try_batch` returns `Single`.
- **A main that keeps moving blames a lone entry.** `run` ends with `Failed("main or the branch kept moving; tried 3 times")`.
- **A PR that changed during the batch drops it to singles.** `prs_ready` returning false (a PR merged, closed or pushed to by hand) gives `Single`.

The lease is not at risk. `fenced_outcome` (`src/lease/fenced.rs`) already reads a non-fast-forward or "fetch first" rejection of the atomic push as `Fenced::Moved`, not `NotOwner`. Renewals only touch `refs/aura-queue/lease`. A test below pins this down.

## Settle outside landings right after each batch fetch

The check runs inside the integrator, right after the fetch every batch attempt already makes. In steady state it adds no network call.

- Move `fetch_batch` and `batch_fetch_failed` into a new `src/integrate/batch/fetch.rs`, which keeps `batch.rs` well under 500 lines. `fetch_batch` returns the target's tip plus the indexes of entries whose branch is missing. When the fetch fails with `lacks_ref` for an entry branch (not the target), it runs one `ls-remote` of all the batch's branches. It then fetches again with only the listed branches and deletes `refs/aura-queue/batch/<i>` for each missing one, so no stale ref from an earlier batch is read. A missing target keeps today's handling.
- Add `src/integrate/outside.rs` with `GitIntegrator::settled_outside(entries, target, missing)`. It returns `Vec<(EntryId, RunOutcome)>`:
  - An entry whose head is on the fetched tip (`on_target`, local, a few ms) is **landed**. It becomes `RunOutcome::Merged` with `merged` set to `landing_of(head, tip)` or the tip, and the note "landed outside the queue: <head> is on main at <tip>; nothing to merge". With a forge, its branch is deleted under a lease on its head, as `already_landed` does.
  - An entry whose branch is missing and whose head is not on main is checked with the forge's new `merged_pr`. A merged PR at that head is **landed** ("PR #n was merged outside the queue"). Otherwise the entry is **removed**: `Failed` with `FailureKind::Cancelled` and "branch X was deleted from origin before it landed, and <head> is not on main; push it again to queue it". A forge error stops the attempt as `forge_stop` does: unavailable holds, anything else ends the attempt.
  - An entry whose branch is present and whose head is not on main, with a forge, is asked `merged_pr` once. This catches a squash or rebase merge made on GitHub with the branch kept. A memo field on `GitIntegrator` (`outside: Mutex<OutsideMemo>`) keeps the `(id, head)` pairs already asked. It is cleared only when the fetched tip differs from both `last_green` (the queue's own landing) and the tip it last saw. So the forge is asked about each entry once, and again only after main moved outside the queue. Forge errors here are logged and skipped, because this check is optional.
- `attempt_batch` calls it after `fetch_batch` on every attempt, Moved retries included. A non-empty result returns the new `BatchOutcome::Settled(Vec<(EntryId, RunOutcome)>)` before any worktree or test work.
- `try_round` (trees) gets the robust fetch only. A missing branch's ref is deleted, so its group is left out and its entry later runs alone. It no longer fails the round. Trees are off in this repo.
- The single path's `landed_and_gone` also asks `merged_pr` for a gone branch whose head is not on main. A squash-merged PR then lands as merged instead of failing "branch gone".

## Treat a moving main as nobody's fault

- Add `BatchOutcome::Moved`. `try_batch` returns it when every `LAND_ATTEMPTS` attempt ended in `Stop::Moved`, instead of `Single`.
- `prs_ready` returns `Err(Stop::Moved)` instead of `false` when any PR changed. The retry fetches again, and `settled_outside` then settles a PR merged by hand (its head is on main, or `merged_pr` says so). A PR pushed to by hand is tested again at its new head.
- Add `RunOutcome::Requeued(String)`: the run was not judged and nobody is at fault. `QueueState::finish` puts the entry back in its place, uncharged, with no hold. A shared `put_back` helper in `src/state/batch.rs` does this, and `release` uses it too. `run` returns it after `LAND_ATTEMPTS` moves instead of `Failed`. `run_one` treats it like a hold for stages and announcements, but sets no hold.
- **Safety net against a false "moved" loop.** `Planner` (`src/batch.rs`) gains a `moved` streak and `kept_moving() -> bool`. Any landing or failure resets the streak. After 3 runs in a row that ended moved:
  - a batch falls back to `run_single`, as today;
  - a lone entry's `Requeued` turns into today's `Failed`, with the reason naming the outside pushes.

  This is 9 test runs of main moving under every test. It keeps a bug that always reports "moved" from looping forever.

## Processor and run record

`Processor::run_batch` (`src/processor/batch.rs`) handles the new outcomes. Neither one touches the planner's size.

- **Settled:** in one `change`, it finishes each settled id with its outcome and releases the rest with "queued again; N of its batch landed or were removed outside the queue". It announces the finished entries, which is how their owners hear: locally through `QueueEvent::Finished`, and on the hub through the mirror's finished notice. It returns `Some`, so the loop claims a full new batch at once.
- **Moved:** it calls `kept_moving()` and puts the entries back, or runs single once the streak is over.

Add `RunCause::Outside` (label `outside`) in `src/runs/mod.rs`. `attribute::batch` records `Settled` and `Moved` as `Requeued`/`Outside`, and `attribute::single` records `Requeued` the same way.

## Forge

`Forge` (`src/forge.rs`) gains `merged_pr(branch, target) -> Result<Option<PullRequest>, ForgeError>`, defaulting to `Ok(None)`. `GhForge` implements it with `gh pr list --head <branch> --base <target> --state merged --limit 1 --json <PR_FIELDS>`. It shares a generalized `list_open` (`list_in_state`), and keeps `gh.rs` under 500 lines by moving the list helpers out if needed. The test `FakeForge` implements it and gains a `squash_merge(number)` helper.

## Tests

The tests go in a new `tests/it/outside_pushes.rs`, registered in `tests/it/main.rs`. They use git only, with no sleeps. "Main moves mid-run" is made by the test check itself: on its first run (a marker file), it pushes a prepared commit from an outsider clone to origin's main.

- A ghost inside a batch: queue a, b, c, d (batch 4), then merge b into origin's main by hand and delete its branch. b ends merged "outside the queue". a, c and d land in one batch with one test run, and no entry fails.
- A deleted branch: c's branch is deleted unmerged. c is removed with the clear reason, and the rest land as one batch.
- A PR merged outside the queue, with `FakeForge`: in one test the merge button (`merge`) is used, in another `squash_merge` with the branch kept. Both are recorded merged, and the rest batch.
- Main moving mid-run, batch: the batch is tested again on the new main and lands. Nothing fails, attempts stay 1, and the outsider commit is on main.
- Main moving mid-run, run under a `RemoteLease`: the lease is still held afterwards.
- Main moving mid-run while bringing in an entry: the check merges b into main and deletes its branch. The retry settles b and the rest land.
- Main moving mid-run, single entry (batch 1): the entry lands, not failed. With a check that moves main on every run, one step leaves it `Queued`, uncharged, and not failed.
- Unit tests:
  - the `Planner` moved streak;
  - `QueueState::finish` with `Requeued`;
  - attribution of `Settled`, `Moved` and `Requeued`;
  - `fetch_batch`'s missing-branch parse.

## Docs, changelog, checks

- Update `docs/merge-queue-runner.md`: §7 "When a batch fails", plus a short "Pushes from outside the queue" part in §10.
- Add the changelog entry `repos/aura-harness/changelog.d/merge-queue-cope-with-outside-pushes-to-rus596.md`.
- Keep every file under 500 lines (`state.rs` is at 489: move `supersede_failures` out if the new arm pushes it over) and every function under 50.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and `bash scripts/check_file_size.sh`. Then ship through the queue.

## Rollout

The fix is in the runner's node binary. It only takes effect once the cloud runner runs a build that has it. The app's supervisor upgrades a runner whose build differs from the app's, so the user's app has to be on the new build, or the runner has to be recycled or restarted. No config change is needed.
