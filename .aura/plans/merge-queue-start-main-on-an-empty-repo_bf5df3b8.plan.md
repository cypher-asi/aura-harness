---
name: 'Merge queue: start main on an empty repo'
overview: Let the merge queue create the target branch (main) itself when the remote has no branch to land on yet, after running the usual checks on that first entry, and let members start work in an empty repo, so a project's first change reaches main without the user pushing by hand.
created_at: 2026-12-06T01:37:00Z
author: 8b899d3698a245311d47de39b0b4140328d482c9cb7b9456bd67a267e2579899
model: claude/claude-opus-5-5
machine: aura-rus523-8b89
todos:
- id: start
  content: git_start_task the branch; add start_commit.rs (async + blocking) with a same-id test
  status: pending
- id: first-landing
  content: 'integrate/first.rs: unstarted-remote check, checks on entry head, unforced create push, Ok(None) from fetch'
  status: pending
- id: record
  content: created_target in RunFacts/RunRecord; detail note; batch and runner intake tolerate a missing target
  status: pending
- id: detect-forge
  content: origin_head ignores aura/ branches; Forge::set_default_branch + GhForge impl; clearer hold text
  status: pending
- id: queue-tests
  content: 'tests/it/empty_remote.rs: first entry creates main, second lands, user folder untouched, failure, forge, develop-only hold'
  status: pending
- id: git-tools
  content: 'aura-exec-tools: start_task and follow_up_branch on an origin without the target, with tests'
  status: pending
- id: app
  content: 'aura-app: member worktree on a commitless repo via the start commit; channel and local_git notes; tests'
  status: pending
- id: cloud
  content: 'aura-engine-cloud: build_source/pack_project on unborn HEAD with start commit; note wording; tests'
  status: pending
- id: docs
  content: docs/target-branch.md section, module docs, changelog.d entry
  status: pending
- id: ship
  content: fmt, clippy, crate tests, file-size check, git_ship; report to COO2
  status: pending
---

# Merge queue: start main on an empty repo

Let the merge queue create the target branch (main) itself when the remote has no branch to land on yet, after running the usual checks on that first entry, and let members start work in an empty repo, so a project's first change reaches main without the user pushing by hand.

## Todos

- [ ] git_start_task the branch; add start_commit.rs (async + blocking) with a same-id test
- [ ] integrate/first.rs: unstarted-remote check, checks on entry head, unforced create push, Ok(None) from fetch
- [ ] created_target in RunFacts/RunRecord; detail note; batch and runner intake tolerate a missing target
- [ ] origin_head ignores aura/ branches; Forge::set_default_branch + GhForge impl; clearer hold text
- [ ] tests/it/empty_remote.rs: first entry creates main, second lands, user folder untouched, failure, forge, develop-only hold
- [ ] aura-exec-tools: start_task and follow_up_branch on an origin without the target, with tests
- [ ] aura-app: member worktree on a commitless repo via the start commit; channel and local_git notes; tests
- [ ] aura-engine-cloud: build_source/pack_project on unborn HEAD with start commit; note wording; tests
- [ ] docs/target-branch.md section, module docs, changelog.d entry
- [ ] fmt, clippy, crate tests, file-size check, git_ship; report to COO2

<!-- end of generated header: edit below -->

## Why the first push falls to the user today

Every landing starts with a fetch of `refs/heads/<target>` from origin (`GitIntegrator::fetch` in `crates/exec/aura-exec-merge-queue/src/integrate.rs`). On an empty GitHub repo that fetch fails with "couldn't find remote ref", and `fetch_failed` (`integrate/trouble/fetch.rs`) turns it into a runner hold: "origin has no branch main to merge onto". The channel view says "merges wait until it exists or the target changes" (`aura-app/src/event_loop/channel_target.rs`). Nothing in the harness can make main, so the user was told to push it.

Three more things break on an empty repo before the queue is even reached:

- A local member's worktree is only made in a repo with a commit (`aura-app/src/isolation/member.rs`, `provision_member_worktree_from` returns `None` without `HEAD`), so on a fresh repo the member works in the user's own folder, where every git tool refuses (`CheckoutGuard`).
- `git_start_task` fetches `origin/<target>` and fails when it is missing, and refuses an unborn `HEAD` as "could not tell which commits origin doesn't have" (`aura-exec-tools/src/git_tool/branches.rs`). `git_ship`'s follow-up check (`follow_up_branch`) fails the same way on a second ship.
- GitHub makes the first branch pushed to an empty repo its default branch. That is an agent's `aura/...` branch, and `learn_remote_default` then points `origin/HEAD` at it, so the target would resolve to the member's own branch (`target/detect.rs`).

`git_ship` itself already copes: its pull skips an origin without the target (`ship.rs`, `pull_branch`), and the cloud pull scripts skip too (`aura-engine-cloud/src/workspace/pull.rs`).

## How the first main gets made

The queue decides a remote is **unstarted** when the fetch reports the target missing and `git ls-remote --heads <remote>` lists no branch outside `aura/`. Only then does it create the target; a remote that has other branches (say `master`, or a mistyped target) keeps today's hold, so the queue never invents a target next to real history.

A new module `integrate/first.rs` lands such an entry:

1. Fetch only the entry's branch into `ENTRY_REF` (missing-branch errors go through `fetch_failed` as today) and check its commit is there.
2. Put the queue's worktree at the entry's head and run the checks that the **entry's own** `.aura/merge-queue.toml` sets, else the inferred ones. There is no target to diagnose against, so a failing check fails the entry directly: no flaky rerun on a target, no broken-target hold, no plain-target settle. `AURA_QUEUE_BASE` is left unset, since nothing is a base; scripts already treat a missing base as "check everything".
3. Push `<head>:refs/heads/<target>` unforced, through the lease's fenced push when there is one (`RemoteLease::push_fenced`) and a plain push otherwise. The remote push part of `land` is split out so both paths share it. If someone created the target meanwhile, the push is rejected, the attempt ends as `Stop::Moved`, and the retry finds the target and merges normally.
4. With a forge, set the repo's default branch to the target (best effort, logged on failure), undoing GitHub's choice of the agent branch. The `Forge` trait gets `set_default_branch` with a no-op default; `GhForge` implements it with `gh api --method PATCH repos/<slug> -f default_branch=<target>` in a new `forge/gh/` file, as `gh.rs` is near 500 lines.
5. The entry lands as `RunOutcome::Merged` with no PR (a PR needs a base) and the note `created main on origin, which had no branch to merge into yet; <checks>`, which becomes the entry's `detail`. The run record gets a new `created_target: bool` (`RunFacts` and `RunRecord` in `runs/mod.rs`, serde default false and skipped when false), with `base` left empty.

`attempt` calls it when `fetch` returns `Ok(None)` (fetch's type changes to `Step<Option<String>>`, `None` meaning an unstarted remote). Entries without a remote are unchanged: a local queue never creates a branch in the user's repo. The batch path falls back to single runs when the target is missing (`fetch_batch` failing on it becomes `Stop::fail`, which already ends in `BatchOutcome::Single`). Batches are already off without a target, since `configured_batch` reads no config. The runner's branch intake (`scan/branches.rs`, `fetch_facts`) fetches the branches again without the target when the target is missing, so its heads read as "not on the target" and get queued.

The user's folder is untouched by all of this: the queue fetches only into `refs/aura-queue/*`, works in its own worktree under the cache folder, and pushes from there. Its checkout, `HEAD`, branches and index stay as they were.

```mermaid
flowchart LR
  A[entry fetched] -->|target found| M[merge, check, land as today]
  A -->|target missing| L{ls-remote: only aura/ branches?}
  L -->|no| H[hold: origin has no main]
  L -->|yes| C[check entry head with its own config]
  C -->|pass| P[push head to refs/heads/main, set default branch]
  C -->|fail| F[entry fails, nothing created]
  P -->|rejected: main appeared| A
```

## Members starting in an empty repo

A repo with no commit at all gives members nothing to branch from, and branches each started as an orphan would be unrelated to each other: the second entry could not merge with the main the first one made. So every member starts from one **start commit**: an empty tree, message `Start`, author and committer `aura <aura@localhost>`, dated 2025-01-01T00:00:00Z, with signing off. Because every field is fixed, git gives it the same id on every machine, so local and cloud members share one root without sending it around. It becomes the root of main when the first entry lands. It goes in a new public module `aura-exec-merge-queue/src/start_commit.rs` with an async `start_commit(dir)` and a blocking `start_commit_blocking(dir)`. Each writes only the two objects (`hash-object -w -t tree`, `commit-tree`), never a ref, and returns the id.

- **Local members** (`isolation/member.rs`): a repo with no commit no longer returns `None`. `start_point` falls back to the start commit when `HEAD` is unborn and neither target ref exists, and the worktree is added on the member's branch there. This writes the member branch ref in the shared repo, as every member worktree does today; the user's checkout stays on its unborn branch. A repo that has commits only locally (zer0 after ENG33's commit) starts members from the local `main` as today, so they carry that commit.
- **`git_start_task`** (`branches.rs`): when the target fetch says the ref is missing, the branch starts at `HEAD` if it has a commit; the commits come along, so the unpushed-commits refusal is skipped. With an unborn `HEAD` it starts at the start commit. `from` says `HEAD (origin has no main yet)` or `the start commit (origin has no main yet)`. `follow_up_branch` returns `None` when origin lacks the target, so a second ship before main exists works.
- **Cloud machines** (`aura-engine-cloud`): `build_source` no longer needs the hub's `HEAD` when `origin/<target>` exists. With neither, it builds from the start commit, made in the hub repo (objects only) and bundled from a scratch repo in a temp folder, so no ref is written in the user's repo. `pack_project` (`hub/seed.rs`) uses the start commit when `HEAD` is unborn and packs no uncommitted changes then. The machine scripts need no change: their pull already skips a missing target. The runner's clone of an empty repo already works with `git clone`.

## Target detection and messages

- `target/detect.rs`: `origin_head` ignores a branch under `aura/`, since an agent branch is never a target. Resolution then falls through to `main` as before.
- The queue's hold for a remote that has other branches says why it won't create main: `origin has no branch main to merge onto, and it has other branches, so the queue won't create it; set the channel's target branch`.
- `channel_target.rs` `missing_note`: when origin's remote-tracking refs hold no branch outside `aura/`, it says `origin has no main yet: the merge queue creates it when it lands the first entry`. Otherwise it keeps today's wording.
- `local_git/sync.rs`: `origin has no main yet; the merge queue creates it with the first entry it lands`.
- `delta/source.rs`: the note for a missing `origin/<target>` adds that the queue creates it with its first landing.

## Tests

The new integration module `tests/it/empty_remote.rs` (with a `mod` line in `tests/it/main.rs`) builds an empty bare origin, a hub repo made with `git init` and an unborn `main` (the user's folder), and an agent clone:

- The first entry, on the start commit, runs a configured check (for example `test -f a.txt`), creates origin's `main` at its head, and records `created main` in its detail and `created_target` in its run record.
- A second entry, branched from the new `origin/main`, lands normally with no `created` note.
- The hub's `HEAD` is still unborn on `main`, it has no `refs/heads/*`, and `git status --porcelain` is unchanged.
- A first entry whose check fails is failed, and origin still has no branch but the agent's.
- With a `FakeForge`, the first entry opens no PR and sets the default branch.
- A remote with a `develop` branch and no `main` still holds.

There are also unit tests for the unstarted-listing check, for the start commit having the same id in two fresh repos, for `origin_head` ignoring `aura/` branches, for `git_start_task` and `git_ship` on an empty origin (`git_tool/tests/branches.rs`, `ship.rs`), for member provisioning on a repo with no commit (`isolation/member/tests`), and for `build_source` on an unborn `HEAD` (aura-engine-cloud).

## Decisions

- The queue creates the target only on a remote whose branches are all `aura/` agent branches. Any other missing target still holds, because there it is more likely a misconfiguration than a new repo.
- The first main is the entry's tested head, pushed unforced. It has no merge commit and no PR.
- An empty repo gets one fixed `Start` root commit, so concurrent members share history. Its cost is one empty commit at the bottom of main.
- A queue with no remote (local entries) never creates a branch, which keeps the rule that nothing creates branches in the user's folder.
- Members still push only their own branches. Main is created only by the queue's integrator, the hub's or the runner's.

## zer0

zer0 has ENG33's commit on its local `main` in the user's folder, and an empty GitHub repo. Once this lands, a member provisioned there starts at that local `main`. Its first `git_ship` pushes an `aura/` branch that carries ENG33's commit, and the queue creates origin's `main` from it after the checks. So the waiting commit lands without a manual push. If no member is working, a member can start a task and ship with no changes; the ship still pushes and queues its branch.

## Work split

The start commit helper goes first, done by me, since three crates use it. After that, the queue work in `aura-exec-merge-queue` (mine), the git tools in `aura-exec-tools`, the app in `aura-app` and the cloud in `aura-engine-cloud` touch disjoint files and run side by side. Docs go in `docs/target-branch.md` (a new section, "A repo with no main yet") and in the module docs of `integrate/first.rs` and `start_commit.rs`. The changelog entry goes in `repos/aura-harness/changelog.d/<branch>.md`. Every touched file stays under 500 lines; `fetch` moves into its own file if `integrate.rs` would go over.
