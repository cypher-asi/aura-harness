---
name: Keep a member's own branch when its cloud machine is started again
overview: A cloud member placed on a fresh machine mid-task gets its branch recreated at origin's main, so its pushed commits vanish from its checkout. Make the machine's branch script resume the member's branch from origin when origin has it, test the reset end to end, and document the cause.
created_at: 2026-12-04T19:40:03Z
author: 130179478c059d923905a4cdbef3b8a4bb2df3ce44d864664493711218df333f
model: claude/claude-opus-5-5
machine: aura-rus395-1301
todos:
- id: start
  content: git_start_task for the fix branch
  status: pending
- id: resume-fn
  content: Add resume_or, RESUMED and parse_resumed in workspace/pull.rs
  status: pending
- id: wire
  content: Use resume_or in start_branch and fork_branch; report the resume in hub/seed.rs
  status: pending
- id: it-test
  content: Add tests/it/resumed_branch.rs reproducing the reset (clean and non-clean, conflict case)
  status: pending
- id: unit-tests
  content: Add fork resume test and adjust the clean-script test in pull/tests.rs
  status: pending
- id: docs
  content: Document cause and fix in docs/software-factory.md sections 6 and 7; add changelog fragment
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, aura-engine-cloud tests and the file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Keep a member's own branch when its cloud machine is started again

A cloud member placed on a fresh machine mid-task gets its branch recreated at origin's main, so its pushed commits vanish from its checkout. Make the machine's branch script resume the member's branch from origin when origin has it, test the reset end to end, and document the cause.

## Todos

- [ ] git_start_task for the fix branch
- [ ] Add resume_or, RESUMED and parse_resumed in workspace/pull.rs
- [ ] Use resume_or in start_branch and fork_branch; report the resume in hub/seed.rs
- [ ] Add tests/it/resumed_branch.rs reproducing the reset (clean and non-clean, conflict case)
- [ ] Add fork resume test and adjust the clean-script test in pull/tests.rs
- [ ] Document cause and fix in docs/software-factory.md sections 6 and 7; add changelog fragment
- [ ] Run fmt, clippy -D warnings, aura-engine-cloud tests and the file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What resets the branch

Cloud members run on a machine of their own, and the hub sets that machine up once per placement (`CloudHub::place` → `seed` → `sync_files` in `crates/engine/aura-engine-cloud/src/hub/seed.rs`). The script it runs is `workspace::start_branch` (`src/workspace.rs`). For a channel member the start is clean, so the script runs two forced checkouts:

- `git checkout -q -f -B '<branch>' <hub head>`, which makes the branch from scratch.
- `start_from_latest` (`src/workspace/pull.rs`): `git checkout -q -f -B '<branch>' 'refs/remotes/origin/<target>'; git clean -q -fd`, which moves the branch to main's tip.

The branch name comes from `agent_branch(display name, code)`, and a member's display name is its task title, so it stays the same for the whole task. Any second placement of the same member therefore recreates the same branch at main's tip and never looks at `origin/<branch>`. That happens when a coordinator runs `cloud_replace` (it destroys the machine and calls `place_reported` again), when a failed start is retried, and when a start lost to an app restart begins again before the member's next work (`cloud/submit.rs` `start_before`). The pushed commits stay on `origin/<branch>`, which matches what RUS382 and RUS372 saw. Unpushed commits go with the old machine; the replace's loss gate already warns about those.

My own machine shows the same steps. The branch reflog says `branch: Created from 9819abd…` and then `branch: Reset to refs/remotes/origin/main`, and the HEAD reflog has the matching `checkout: moving from <branch> to <branch>`. That is exactly `start_branch` followed by `start_from_latest`. Nothing outside the harness is involved.

## What was ruled out

- **Merge queue:** it works only in its own worktree and private refs. `land_local` moves only the target branch.
- **`git_ship` and `git_push`:** they only merge `origin/<branch>` and `origin/<target>` into the branch, never reset it.
- **`git_start_task`:** it uses `checkout -b` with a free name, so it can't overwrite a branch.
- **The hub's pull back:** it fetches into the hub's project and never touches the machine.
- **`local_git/sync.rs`:** it moves only the local target, and recovery keeps that target's commits on a branch first.
- **Local members:** `isolation/member.rs` `add_worktree` reuses a member branch that already exists (`worktree add <path> <branch>`, no `-B`) and makes a new one only with `-b`. `local_git/sweep.rs` deletes only branches whose commits another ref holds. So the local path doesn't reset branches. The doc note will say so.

## The fix: resume the branch from origin

Add `resume_or(name, target, otherwise)` in `src/workspace/pull.rs`. It returns shell that tries to fetch `+refs/heads/<name>:refs/remotes/origin/<name>`, bounded by the same timeout as the pull. If origin has the branch, the script checks it out there (`checkout -q -f -B '<name>' 'refs/remotes/origin/<name>'; clean -q -fd`), prints one `aura-resume: origin/<name> at <sha>` line, and then runs `pull_latest(target)`, so main is merged on top. A conflicting merge is aborted, and the branch stays exactly as pushed. If origin has no such branch (or can't be reached), the script runs `otherwise`, the current behaviour. The script never fails a placement, because every step it adds sits inside the `if` condition.

```sh
if git remote get-url origin >/dev/null 2>&1 && \
   $to git fetch -q --no-tags origin '+refs/heads/<name>:refs/remotes/origin/<name>' >/dev/null 2>&1 && \
   git checkout -q -f -B '<name>' 'refs/remotes/origin/<name>'; then
  git clean -q -fd; echo "aura-resume: origin/<name> at $(git rev-parse --short HEAD)"; <pull_latest>
else <start_from_latest or pull_latest>; fi;
```

Wire it in:

- `start_branch`: when there is a remote URL, the pull step becomes `resume_or(name, target, start_from_latest | pull_latest)`, for clean and non-clean starts alike. The base is still marked after it, so it is the resumed tree.
- `fork_branch`: after `checkout -q -B '<name>'`, use `resume_or(name, target, pull_latest)`, so a fork that is placed again keeps its pushed branch too.
- Add `RESUMED` and `parse_resumed` next to `PULLED` and `parse_pulled`, and re-export them from `workspace.rs`. In `hub/seed.rs`, `report_pull` also shows a `branch` boot fact ("resumed origin/<name> at <sha>") when the line is there.
- Update the module docs of `workspace.rs` and `pull.rs`. Their invariants gain one rule: a branch origin already has is never started anywhere else.

This matches what `git_ship` already assumes. It treats `origin/<branch>` as the agent's own and merges it first (`pull_branch(own)`). Members are new per task, so a name reused for unrelated work is not a concern.

## Tests

- **New integration test** `crates/engine/aura-engine-cloud/tests/it/resumed_branch.rs`, with `mod resumed_branch;` added in `tests/it/main.rs`. It sets up real repos: a hub, a bare origin, and a machine built with `clone_snapshot`. In the machine's local config, `url.<origin path>.insteadOf=https://github.com/acme/app.git` lets `start_branch` keep its GitHub-only URL check. The test goes through these steps, once with `clean` true and once with false:
  - Place the machine. The branch starts at origin's main, with no resume line.
  - Commit on the branch and push it.
  - Land a commit on main.
  - Replace the machine (a fresh snapshot) and place it again.
  - Assert that the branch is checked out, that it holds the member's commit and the landed one, that the resume line names `origin/<branch>`, and that the pull says `merged origin/main`.

  Without the fix, the member's commit is missing, which reproduces the reset.
- **A second integration test:** a resumed branch that conflicts with main stays at the pushed tip, with no merge in progress and a clean status.
- **`src/workspace/pull/tests.rs`:** add a fork test, where `fork_branch` on a disk whose origin has the child's branch resumes it. Also adjust `a_clean_new_machine_gets_no_uncommitted_changes_and_starts_from_main`. The clean script now holds one merge, the one on the resumed branch, so the test should assert that the only `merge -q --no-edit` comes after the `refs/remotes/origin/aura/a-b` checkout. The file stays under 500 lines.

## Docs and changelog

- In `docs/software-factory.md` section 6, extend step 1 to say a branch origin already has is resumed from there, with main merged on top. In section 7, under Cloud channels, add a short note, "Why member branches went back to main". It covers the cause (a second placement re-ran `checkout -f -B <branch> origin/main`), the triggers (`cloud_replace`, retried or restarted starts), the fix, and that local worktrees were checked and never reset a branch.
- Add `repos/aura-harness/changelog.d/<branch tail>.md` under Fixed.

## Checks

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-engine-cloud --all-targets -- -D warnings`
- `cargo test -p aura-engine-cloud`, including `--test it resumed_branch::`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
