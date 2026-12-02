---
name: Channel members work in, and ship from, the channel's repo
overview: 'New local channel members have been landing in a private git worktree under the data dir since 989a6b6f4 (Nov 28). Their prompt points them at the shared project folder their tools can''t reach, so they think they''re stuck in a sandbox. Make that worktree a first-class checkout of the channel''s repo: tell the member it works there, start it from the queue target, let its git commands write the repo''s git dirs, and pin it all with a test.'
created_at: 2026-12-01T22:58:36Z
author: bc2c2ede3150e8f2e5238565ef8c1b5891bd22e67d2a41b866524b2f6da88f58
model: claude/claude-opus-5-5
machine: aura-rus213-bc2c
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: start-point
  content: Start new member worktrees at origin's queue target in isolation/member.rs, with a unit test
  status: pending
- id: prompt
  content: Name a worktree member's own folder in its channel block; add the checkout sentence for coordinators
  status: pending
- id: confine
  content: Split confine.rs into confine/mod.rs + tests.rs; add a linked worktree's git dirs to writable_roots, with a test
  status: pending
- id: it-test
  content: 'Add channels/tests/member_repo.rs: member works in, starts from, and ships from the channel''s repo'
  status: pending
- id: docs
  content: Update docs/software-factory.md and add a changelog.d fragment
  status: pending
- id: verify
  content: Run fmt, clippy, aura-app and aura-exec-tools tests, and the file-size check
  status: pending
- id: ship
  content: Ship through the merge queue and report root cause and next steps to COO2
  status: pending
---

# Channel members work in, and ship from, the channel's repo

New local channel members have been landing in a private git worktree under the data dir since 989a6b6f4 (Nov 28). Their prompt points them at the shared project folder their tools can't reach, so they think they're stuck in a sandbox. Make that worktree a first-class checkout of the channel's repo: tell the member it works there, start it from the queue target, let its git commands write the repo's git dirs, and pin it all with a test.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Start new member worktrees at origin's queue target in isolation/member.rs, with a unit test
- [ ] Name a worktree member's own folder in its channel block; add the checkout sentence for coordinators
- [ ] Split confine.rs into confine/mod.rs + tests.rs; add a linked worktree's git dirs to writable_roots, with a test
- [ ] Add channels/tests/member_repo.rs: member works in, starts from, and ships from the channel's repo
- [ ] Update docs/software-factory.md and add a changelog.d fragment
- [ ] Run fmt, clippy, aura-app and aura-exec-tools tests, and the file-size check
- [ ] Ship through the merge queue and report root cause and next steps to COO2

<!-- end of generated header: edit below -->

## What goes wrong today

Commit 989a6b6f4 ("Close the last ways around the merge queue", Nov 28) gave each member of a **local** channel its own git worktree, so that one member's `git_ship` can't commit another member's work. Both ways of starting a member do this (`add_agent` → `give_own_folder`, and `join_parent_channel` → `own_folder`, in `crates/surface/aura-app/src/event_loop/channels/join.rs`). The worktree goes in `<data dir>/worktrees/<agent hex>` on branch `aura/<definition>-<hex8>`, via `isolation::member::member_folder`. The registry saves that folder as the member's own. `project_folder()` returns it, and the kernel's `workspace_base` comes from it (`harness/kernel.rs`). So the member's file tools, `run_command` and git tools are all rooted there.

ENG11 was started before that commit, so its saved folder is the project folder itself, which is the checkout the deck dev server serves. ENG12–14 were started afterwards, so each one got a worktree. The agent type, the channel's placement and the project path are not the cause. The cause is when each member started.

The worktree does belong to the same repository: same history, same `origin`, and the queue keys on the common git dir, so `git_ship` from it would land. But three things make it look like, and partly act like, a separate sandbox:

- **The prompt sends the member to the wrong folder.** The member's `<channel>` block (`channels/prompt.rs`, `write_about`) says "Project: wilder (/…/wilder). The channel's agents work there." Local agents get no line naming their workspace root. The coordinator gets the same line and briefs with absolute project paths. When the member writes there, it hits `SandboxViolation`, so it decides its tools only reach a sandbox. It then builds a patch it can't apply and won't ship from what it takes to be a copy. That is exactly what ENG12 did.
- **The worktree starts from whatever HEAD the shared checkout is on.** That is often ENG11's current task branch. If ENG11 has commits there that aren't pushed yet, the new member's `git_start_task` refuses ("commits origin doesn't have… ship them first"), and its `git_ship` would carry ENG11's commits along with its own.
- **Under yolo, Landlock blocks the worktree's git dirs.** `confine::writable_roots` only lets confined commands write inside the workspace. A linked worktree keeps its index and HEAD in `<repo>/.git/worktrees/<name>` and its objects in `<repo>/.git`. So `git add`, `git commit` or `git checkout` run through `run_command` fail, even though the `git_*` tools (which aren't confined) work.

## The fix

Keep the worktrees. Sharing one folder again would bring back the cross-commit problem the worktrees were added to fix. The `shares_folder` hook already refuses to auto-ship from a shared folder. Instead, make the worktree a checkout of the channel's repo that the member knows about and can fully use.

- **Prompt (`channels/prompt.rs`).** When a member's own folder is a member worktree (`isolation::member::is_member_worktree(data_dir, folder)`), its block names that folder as where it works. The new line says it is the member's own git worktree of the project's repository, on its own branch. It says file, command and git tools run there, and the project folder is the shared checkout it must leave alone. It ends with "ship with `git_ship`; the merge queue lands it". The coordinator's project line keeps its current text, so the existing `summaries.rs` assertion still holds. One sentence is added: each member works in its own checkout of the repository (a worktree here, a clone on a cloud machine), and briefs name files by their path inside the project. The block stays the same from turn to turn, so the prompt cache isn't affected.
- **Start point (`isolation/member.rs`).** `provision_member_worktree` makes a new branch at `refs/remotes/origin/<target>` when that ref exists, and falls back to HEAD when it doesn't. The target comes from `.aura/merge-queue.toml` at the repo's top, read with `aura_exec_merge_queue::target_in`, else `DEFAULT_TARGET`. This keeps the file local-only and uses only `rev-parse`, so the `docs/invariants.md` exception for this file still holds. An existing branch is reused as it is.
- **Confinement (`aura-exec-tools/src/confine.rs`).** When the workspace sits in a linked worktree (the nearest `.git` going up from it is a file reading `gitdir: …`), `writable_roots` adds that gitdir and the common dir its `commondir` names. `confine.rs` is 494 lines, so it becomes `confine/mod.rs` with its tests in `confine/tests.rs` before anything is added. The new roots grant nothing beyond what a member sharing the project folder already has, since that member's `.git` sits inside its workspace. The run_command push guard is a separate mechanism and is not affected.

## The test that would have caught it

Add `channels/tests/member_repo.rs`, registered in `channels/tests/mod.rs`. It builds a local channel on a git project with a bare `origin`. The project's main checkout sits on another member's branch with a commit that hasn't been pushed, standing in for ENG11. The test then starts a member the way `assign` does (`add_member`) and asserts:

- The member's folder is a worktree of the channel's repository: `RepoPaths::of` on it gives the same `common` as on the project folder, which is the key `FactoryService::take` queues by.
- It starts at `origin/main`, not at the other member's commit.
- `channel_prompt` for the member names that folder as where it works.
- `start_task_branch` and then `git_ship_impl` from the member's folder succeed, and the shipped branch is on `origin` without the other member's commit.

Before this fix, the prompt check and the `start_task_branch` check fail. Smaller tests sit beside the code: one in `isolation/member/tests.rs` for the start point, and one in `confine/tests.rs` for the worktree's git dirs among the writable roots, built from a real `git worktree add`.

## Existing members, and what's left out

The fix is in the hub app, so the local hub has to be rebuilt and restarted. No new machines are needed. After the restart, ENG12–14 see the corrected prompt on their next turn and can ship from the worktrees they already have. If one of them started on ENG11's unpushed commits and `git_start_task` refuses, the clean fix is to archive it and assign a fresh member. ENG11 is unaffected.

Cloud-channel members already work in a clone and are told so (`<cloud_git>`), so nothing changes for them beyond the coordinator's sentence. To preview the deck, a worktree member can run the dev server in its own worktree. The user's checkout gets the change once it lands on main and is pulled.

I'll note in the report that the evidence is from the code and git history. I couldn't see the wilder-world channel's own records from this machine.

## Wrap-up

Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-app` and `cargo test -p aura-exec-tools` from `repos/aura-harness`, plus `bash scripts/check_file_size.sh`. Add a changelog fragment in `repos/aura-harness/changelog.d/` named after the branch. Note the member-worktree behaviour in `docs/software-factory.md`. Ship through the queue.
