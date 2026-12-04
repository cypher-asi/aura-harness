---
name: Deterministic landing merge (roadmap 3.4)
overview: Make the queue's merge commit a pure function of (target tip, agent head, entry), so a retried or restarted run rebuilds the same sha or finds its own merge on main. Add a guard so the queue never merges a merge it made itself, and record the q883 finding and decisions in the roadmap.
created_at: 2026-12-04T05:10:31Z
author: 92efd72cced18a457e0b22375322f524f82fc1464e20bd73415b444d47dc837e
model: claude/claude-opus-5-5
machine: aura-rus318-92ef
todos:
- id: branch
  content: git_start_task for the deterministic landing merge
  status: pending
- id: stamp
  content: 'Add integrate/stamp.rs: merge_message plus restamp (commit-tree, fixed identity, dates, parents) with unit tests'
  status: pending
- id: merge-commit
  content: Use the stamp in GitIntegrator::merge_commit (record base before merging)
  status: pending
- id: landing-of
  content: Record the queue's own merge via landing_of in already_landed, attempt and run.rs
  status: pending
- id: agent-head
  content: 'Add integrate/agent_head.rs: move branch_tip, unwrap queue-made tips, close PR after landing; batch_head skips them'
  status: pending
- id: it-tests
  content: Add tests/it/reproducible_landing.rs with the four integration tests
  status: pending
- id: docs
  content: Update the roadmap (3.4 done, q883 finding, decisions), merge-queue-runner.md and the changelog entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, crate tests and check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Deterministic landing merge (roadmap 3.4)

Make the queue's merge commit a pure function of (target tip, agent head, entry), so a retried or restarted run rebuilds the same sha or finds its own merge on main. Add a guard so the queue never merges a merge it made itself, and record the q883 finding and decisions in the roadmap.

## Todos

- [ ] git_start_task for the deterministic landing merge
- [ ] Add integrate/stamp.rs: merge_message plus restamp (commit-tree, fixed identity, dates, parents) with unit tests
- [ ] Use the stamp in GitIntegrator::merge_commit (record base before merging)
- [ ] Record the queue's own merge via landing_of in already_landed, attempt and run.rs
- [ ] Add integrate/agent_head.rs: move branch_tip, unwrap queue-made tips, close PR after landing; batch_head skips them
- [ ] Add tests/it/reproducible_landing.rs with the four integration tests
- [ ] Update the roadmap (3.4 done, q883 finding, decisions), merge-queue-runner.md and the changelog entry
- [ ] Run fmt, clippy -D warnings, crate tests and check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What q883's double subject was

Main has two q883 merges in a row. `128974a` merges main `b68cd03` (q881) with the agent's head `797e48d`. `5028ea3` merges the same `b68cd03` with `128974a`, and both have the same tree. So this is the nested pattern from q874: one landing built twice, the second time on top of the queue's own merge.

The q881 fix didn't miss it. The runner was still on a build from before q881. PR #467's timeline (`gh api .../issues/467/timeline`) shows `aura merge queue` committing both `128974a` (04:56:18) and `5028ea3` (04:59:32) onto the PR branch, and GitHub records the PR's head and merge commit as `5028ea3`. Only `push_to_branch` did that, and q881 deleted it. q881 had landed at 04:51:57, about 4 minutes before q883's first build, which is too soon for the runner to have upgraded (`UPGRADE_EVERY` is 6 h). Neither merge has the `Aura-Queue-Entry` trailer, which is also consistent with an old build. The fix is already on main. It only needs the runner to be upgraded or recycled. This work adds a guard so the same thing can't happen even when a branch tip is a queue merge. The report must say that the runner must run a build at or after q881.

## How the merge becomes reproducible

Today `GitIntegrator::merge_commit` in `src/integrate.rs` runs `git merge --no-ff -m <message> <head>`. That uses wall-clock dates, and a conflicted merge is committed by `resolve::settle` with `MERGE_MSG` and the queue as author. A new module, `src/integrate/stamp.rs`, rewrites whatever the merge produced into one canonical commit:

- Before merging, record `base`: the worktree's `HEAD`. That is the target for one entry, or the chain so far in a batch.
- Merge, settle generated-file conflicts and fold moved roots exactly as now. Those steps only decide the tree.
- Then `restamp` runs `git commit-tree <HEAD^{tree}> -p <base> -p <head> -m <message> --no-gpg-sign` with fixed identity and dates, and moves the worktree there with `reset --soft`. The committer is always the queue. The author is the credited agent, or the queue. `GIT_AUTHOR_DATE` and `GIT_COMMITTER_DATE` are both `"<secs> +0000"`, where secs is the later committer time of `base` and `head`, read with one `git log --no-walk=unsorted --format=%ct base head`. The message is the existing subject plus the `Aura-Queue-Entry: qN <branch> <head>` trailer, plus any credit trailers. Building it moves out of `merge_commit` into a pure `merge_message(entry, credit)` in `stamp.rs`, which keeps `merge_commit` under 50 lines. The text stays the same, so `runner/seed.rs` and `runner_ids` still parse it.
- The sha then depends only on the tree, the two parents in fixed order, the message and the identity. All of those are functions of (target tip, agent head, entry id, origin). A batch chain is reproducible link by link, because each link's `base` is the previous link.

Because only `merge_commit` changes, the single, PR and batch paths all get it, and `resolve.rs` and `moved_roots.rs` keep their public signatures. A side effect: a merge that conflicted only in generated files now credits the agent as author, like an ordinary merge. Before, `git commit` fell back to the queue.

## Finding its own merge on main

Today, a retry whose agent head is already on the target is recorded with `merged` set to the target's tip, or the PR's `merge_commit`. If main has moved on since, that names someone else's commit. A helper `landing_of(head, tip)` in `src/integrate/land.rs` uses `git::landing_commit` (the first-parent merge that took the head in), falling back to the tip. It is used in three places: `already_landed` in `pull_request.rs` (before the PR's `merge_commit`), the push path's "already on the target" branch in `attempt`, and the `landed_and_gone` branch in `integrate/run.rs`. A run cut off after its push, or whose push reply was lost (`land`/`land_fenced` already check `remote_holds` on error), now records the queue's own merge. A run cut off before the push rebuilds the identical commit. No path builds on the queue's merge.

## Never merging the queue's own merge

A new module, `src/integrate/agent_head.rs`, takes over `branch_tip` from `pull_request.rs`, which keeps that file under 500 lines. It returns `BranchHeads { tip, agent }`. When the fetched tip is a commit the queue made (`git::made_by_queue`, committer `merge-queue@aura.local`), it follows second parents down to the first commit the queue didn't make, through at most 8 queue merges (q874 nested 3). The result must still hold the queued commit. If it can't get there, the entry fails with a clear reason.

`attempt_pr` checks `on_target` with the agent head and tests and lands the agent head. `merge_pr` compares the PR's head with the tip it read. If the tip was a queue merge, that merge isn't on main afterwards, so GitHub won't mark the PR merged. The queue then closes the PR with a comment naming the landing, the agent head and the leftover queue merge. The branch is deleted with its lease on the tip, as before. In a batch, `batch_head` returns `None` for a queue-made tip, so the entry leaves the chain and runs on its own path. Nothing is pushed to the branch. That keeps item 5's invariant.

## Tests

The new integration module `tests/it/reproducible_landing.rs` gets a `mod` line in `tests/it/main.rs`. It uses a local helper that commits with fixed `GIT_*_DATE`, so the date assertions can't pass by clock luck on the old code:

- **Same inputs, same commit:** main and the agent head have fixed past dates. A `before_next_merge` hook closes the PR, so the first run fails after building and testing; its tested merge is read from the Success statuses. Reopen the PR, requeue the entry with `QueueAction::Requeue` (the id stays the same) and process it. Main must equal the first run's sha. Its parents are `[main, head]`, its author and committer dates equal the later parent's, its committer is the queue, and the message has the trailer.
- **Retry finds its own merge:** queue A lands M. Restore the branch on origin, as if the cut-off run never deleted it, and move main on with another commit. A fresh queue B (second clone, own work root) enqueues the same push. It records Merged with `merged == M`, main doesn't move, and main has exactly one merge of the branch.
- **Lost push reply** (`#[cfg(unix)]`): a `post-receive` hook sleeps past a 2 s `git_timeout`, so the push lands but the reply is lost. The entry records Merged at main's tip, with parents `[before, head]` and one merge subject.
- **Queue merge on the branch (the q874/q883 shape):** push a queue-committed merge Q of main and H onto the agent's branch, then enqueue H. Main's second parent must be H, Q must not be on main, there is one merge subject, and the PR is closed with a comment and its branch deleted. This fails on today's code.

Unit tests in `src/integrate/stamp/tests.rs`: restamping two separate `git merge` runs of the same base and head gives the same sha with dates equal to the later parent's. The parent order is fixed. `merge_message` carries the trailer and the credit.

## Docs, changelog and checks

- `docs/merge-queue-roadmap.md`: mark 3.4 done, give the q883 finding with the PR #467 evidence, add q883 to the incidents table, and add a "Decisions made building 3.4" section covering: dates are the later parent's committer time, not the clock; the rebuild doesn't search for an existing tested merge, because rebuilding gives the same sha; the reproducible merge replaces conflict-commit text with the canonical message; a branch tip made by the queue is unwrapped to the agent's head and its PR closed rather than restored by a push.
- `docs/merge-queue-runner.md`: one sentence in "Testing and landing" saying merges are reproducible.
- Changelog: `repos/aura-harness/changelog.d/deterministic-landing-merge-rus318.md`.
- From `repos/aura-harness`, all must be clean: `cargo fmt --all -- --check`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and `bash scripts/check_file_size.sh`. Then `git_ship`.
