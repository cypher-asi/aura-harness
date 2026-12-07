---
name: First push of main to an empty repo
overview: When an agent's initial commit sits on `main` and origin has no `main` yet, `git_ship` moves that work onto the agent's own `aura/...` branch and ships it, and the merge queue (which already creates a missing target from the first entry) makes it origin/main. Repos that already have a `main` keep today's refusal.
created_at: 2026-12-06T03:54:38Z
author: 2dad582bcc726f960ee47a7d3552ae90cb3be3776ece5050649f120c23e4ffae
model: claude/claude-opus-5-5
machine: aura-rus570-2dad
todos:
- id: start
  content: git_start_task for the first-push work
  status: pending
- id: first-ship
  content: Add git_tool/first_ship.rs and wire it into git_ship_hooked and GitShipTool
  status: pending
- id: tests
  content: Add tests/first_ship.rs (empty origin to origin/main via the queue, unborn main, main exists still refused) and fix the two existing tests
  status: pending
- id: docs
  content: Update docs/target-branch.md and add the changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, file-size check and the crate tests
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# First push of main to an empty repo

When an agent's initial commit sits on `main` and origin has no `main` yet, `git_ship` moves that work onto the agent's own `aura/...` branch and ships it, and the merge queue (which already creates a missing target from the first entry) makes it origin/main. Repos that already have a `main` keep today's refusal.

## Todos

- [ ] git_start_task for the first-push work
- [ ] Add git_tool/first_ship.rs and wire it into git_ship_hooked and GitShipTool
- [ ] Add tests/first_ship.rs (empty origin to origin/main via the queue, unborn main, main exists still refused) and fix the two existing tests
- [ ] Update docs/target-branch.md and add the changelog.d entry
- [ ] Run fmt, clippy -D warnings, file-size check and the crate tests
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where ENG33's refusal comes from

The merge queue half already exists: since `a0fda48233` (RUS523, this morning) `aura-exec-merge-queue/src/integrate/first.rs` creates the target from the first entry when the remote has no branch but agents' `aura/...` ones, and `git_start_task` / member worktrees start from `HEAD` or the fixed start commit while origin has no target.

The gap is an agent whose initial commit is **on `main` itself** (a fresh clone of an empty repo checks out an unborn `main`; `git_commit` allows a commit there because `check_commit_branch` skips an unborn `HEAD`). Its `git_ship` is then refused with `GitToolError::ProtectedBranch` ("`main` only changes through the merge queue: push your own branch..."), raised in two places:

- `aura-exec-tools/src/git_tool/checkout.rs`, `check_commit_branch`, which `GitShipTool` runs through `check_tool(ctx, Act::Commit)` under the hub's checkout guard.
- `aura-exec-tools/src/git_tool/ship.rs`, `git_ship_hooked`, through `resolve_branch` -> `check_not_protected` and `check_not_queue_target`.

On an unborn `main` with only uncommitted work, `git_ship` instead fails reading the branch (`rev-parse --abbrev-ref HEAD`). If zer0's hub predates `a0fda48233`, the queue half was missing there too.

## Decision: the queue creates main; git_ship moves the work off main

Of the two approaches, the queue landing the first branch as `main` is the safer one, and it is already built: it runs the entry's checks first, pushes unforced and fenced on the landing lease, and only on an unstarted remote. Letting `git_ship` push `main` would add a second code path that writes the protected branch, skip the checks, and race with another member creating `main`. So no agent ever pushes `main`; `git_ship` only gets out of the way.

New behaviour of `git_ship`: when `HEAD` is on a protected branch or the queue target, and `origin` exists and has **neither that branch nor the target**, it creates the agent's own branch at `HEAD` (or at the start commit when `HEAD` is unborn), checks it out with the uncommitted work kept, and ships that branch as usual. The queue then creates `main` from it. In every other case (no origin, origin has `main` or the target, origin unreachable) the refusal is exactly as today.

## Changes

- Add `aura-exec-tools/src/git_tool/first_ship.rs` with `move_off_unstarted_target(workspace, &ShipRequest) -> Result<Option<String>, GitToolError>`:
  - Read the branch and whether `HEAD` is unborn from `git status --porcelain=v2 --branch` (`# branch.head`, `# branch.oid (initial)`); both are on the executor allow-list already, so no new subcommand.
  - Return `None` unless the branch is in `PROTECTED_BRANCHES` or `check_not_queue_target` refuses it, and unless `remote_url` finds an origin.
  - `ls-remote --heads origin refs/heads/<branch> refs/heads/<target>` with the push policy's per-attempt timeout, matching names exactly; any hit returns `None`, an error propagates.
  - Name the branch `task_branch(task or "first commit", code)`, the code from the pin (`agent_code`) else `NO_CODE` (made `pub(super)` in `tools_start.rs`); take the first free name via `branches::free_name` (made `pub(super)`); check it with `resolve_branch` against the pin and protected branches before touching anything.
  - `checkout -q -b <name> <HEAD or start commit>`, log it, return the name.
- In `ship.rs`, `git_ship_hooked`: take the folder lock first, then call `move_off_unstarted_target` before `current_branch` / `resolve_branch`, so the existing checks run on the new branch. Document the case in the module invariants.
- In `tools_ship.rs`, `GitShipTool` calls `check_tool(ctx, Act::Other)`: the commit-branch check moves into `git_ship_hooked`, which already runs `check_not_protected` and `check_not_queue_target` on the branch it will commit to, guarded or not. Update the `checkout.rs` module doc to say so.
- Register `mod first_ship;` and a layout line in `git_tool/mod.rs` (stays under 500 lines).

## Tests

New `src/git_tool/tests/first_ship.rs` (with `mod first_ship;` in `tests/mod.rs`):

- An initial commit on `main` of an empty bare origin, plus uncommitted work, ships on `aura/first-commit-<code>`; origin then has only that branch. A merge queue on a hub folder (`GitIntegrator`, `QueueConfig::unchecked("main")`, `MergeQueue::open`, `process_next`) lands it, and origin `main` equals the shipped head and contains the initial commit.
- An unborn `main` with only uncommitted files ships on a branch whose root is the start commit.
- Once origin has `main`: `git_ship` from `main` is refused with `ProtectedBranch` before committing, through `git_ship_impl` and through `GitShipTool` under a `CheckoutGuard`; `git_push_impl` to `main` is refused; origin `main` is unchanged.

Existing tests that relied on an empty origin to see the refusal get an origin target first: `shipping_from_a_protected_branch_is_refused_before_committing` moves into the new file as the "main exists" case, and `the_queue_target_a_repo_configures_is_protected_too` pushes `trunk` to origin before shipping from it.

## Docs and changelog

- `repos/aura-harness/docs/target-branch.md`, "A repo with no main yet": a new step saying an initial commit made on `main` ships from the agent's own branch, the conditions, and the design decision (why the queue, not `git_ship`, pushes `main`).
- `repos/aura-harness/changelog.d/<branch>.md` with a `### Title`, `##### Fixed` entry.

## Checks and shipping

From `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-exec-tools --all-targets -- -D warnings`, `cargo test -p aura-exec-tools git_tool::`, `cargo test -p aura-exec-merge-queue --test it empty_remote::`, `bash scripts/check_file_size.sh`; then `git_ship`.

The user's hub must be rebuilt and restarted on the new `main` before zer0 benefits: the git tools run in the hub process (and cloud nodes run the hub's build).
