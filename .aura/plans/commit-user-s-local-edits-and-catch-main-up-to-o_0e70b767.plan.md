---
name: Commit user's local edits and catch main up to origin
overview: Snapshot everything uncommitted in /home/n3o/code/aura-harness as one commit kept on a backup branch, then move local main to origin/main plus a commit carrying only the user's genuinely new files, taking main's version wherever the local copy is a stale pre-merge file.
created_at: 2026-12-09T20:15:50Z
author: cf5976be6e4ca32d280b958cced9367630c136c5a5596ac93bc78cc74305e812
machine: local
todos:
- id: snapshot
  content: Fetch origin, git add -A and commit everything on main as snapshot C
  status: completed
- id: backup
  content: Create backup/local-edits-2026-12-09 at C
  status: completed
- id: build
  content: On detached origin/main, check out only the genuine paths from C and commit C'
  status: completed
- id: verify
  content: Verify C' differs from origin/main only by the plans and .aura/out, with blobs matching C
  status: completed
- id: move-main
  content: 'git switch -C main at C'' — blocked: sandbox can''t write the checkout''s working tree; catchup/main-2026-12-09 holds C'' for the user to switch to'
  status: cancelled
- id: report
  content: Report backup branch, SHAs, and summary to COO2
  status: completed
---

# Commit user's local edits and catch main up to origin

Snapshot everything uncommitted in /home/n3o/code/aura-harness as one commit kept on a backup branch, then move local main to origin/main plus a commit carrying only the user's genuinely new files, taking main's version wherever the local copy is a stale pre-merge file.

## Todos

- [x] Fetch origin, git add -A and commit everything on main as snapshot C
- [x] Create backup/local-edits-2026-12-09 at C
- [x] On detached origin/main, check out only the genuine paths from C and commit C'
- [x] Verify C' differs from origin/main only by the plans and .aura/out, with blobs matching C
- [-] git switch -C main at C' — blocked: sandbox can't write the checkout's working tree; catchup/main-2026-12-09 holds C' for the user to switch to
- [x] Report backup branch, SHAs, and summary to COO2

<!-- end of generated header: edit below -->

## What is actually uncommitted

The work happens in the user's checkout at `/home/n3o/code/aura-harness`, not in my worktree, so `git_start_task` and `git_ship` are not used and nothing is pushed. Local `main` sits at `da79d1fe0` (q1488), 93 commits behind `origin/main` (`5cea5e82c`). There is no merge or rebase in progress, no stash, no hooks, and every tracked change is already staged (`git diff` against the index is empty).

The staged changes fall into three groups, checked blob by blob:

- **20 new plan files** under `.aura/plans/`. One of them, `notes-rebuild-textcat-as-aura-s-native-notes-app_3b278387.plan.md`, is byte-identical to the copy already on `origin/main`; the other 19 do not exist on `origin/main` at all. These are the user's own work.
- **128 stale files** (the rest of the staged list, including `modes.rs`, the footer golden file, `button/look.rs` and `repos/aura-website/README.md`). Every one of them is byte-identical to the version from just before one of four PRs that are already merged on main: the xyolo label (q1483, `ddd4f6bdd`), zui phase 2 (q1484, `12d28ca63`), aura-website polish (q1486, `87a724181`) and zui phase 3 (q1487, `882d0d0ae`). The index covers exactly the union of those four merges' files and nothing else, while the later merges (q1485, q1488) are present. So these are not the user's edits but a working tree that missed four merges; committing them as-is would silently revert those PRs. Main has replaced them with newer versions, so per the brief main's version wins.
- **762 untracked files, about 26 MB**: `.aura/out/cleanup.sh`, `cleanup-finish.sh`, `cleanup-2026-12-08.txt` and `.aura/out/cleanup-archive/`, the plans, tasks and out folders salvaged from the agent worktrees removed on 2026-12-08. `.aura/out` is already tracked on main (`gate-post/`, `transplant.py`) and none of these paths collide with it. `.gitignore` already excludes the archive's `node_modules/` and `dist/`, and a scan found no real secrets (only placeholder Postgres URLs and branch names). These are kept.

## Step 1: Snapshot and back up

Run `git fetch origin` and record `O=$(git rev-parse origin/main)`. Then `git add -A` (which respects `.gitignore`) and commit on `main` as one commit, `C`, with a message naming it as the pre-catch-up snapshot of local edits. Create `backup/local-edits-2026-12-09` pointing at `C` before touching anything else. From then on every original byte is reachable from that branch.

## Step 2: Build the commit that goes on top of main

Compute the genuine path list as `git diff --name-only da79d1fe0 C`, minus the 128 stale paths and the `modal/update.rs` and `modal/keys.rs` rename pair. That leaves the 20 plan files and the 762 `.aura/out` files. Then:

```sh
git switch --detach "$O"
git checkout "$C" -- <genuine paths>
git commit -m "Add local plans and the 2026-12-08 cleanup archive"
```

This works on a clean tree because everything is already in `C`. The new commit `C'` holds the 19 new plans and the `.aura/out` files. The notes-rebuild plan is identical on main, so it adds nothing.

## Step 3: Verify, then move main

Check before moving any ref:

- `git diff --name-only $O HEAD` lists only the 19 plans and the `.aura/out` additions.
- Each of those paths has the same blob in `HEAD` as in `C`.
- None of the 128 stale paths differ between `HEAD` and `$O`.

If anything fails, stop with `main` still at `C` and the backup in place, and report it. If it all passes, run `git switch -C main` to point `main` at `C'` (only a ref move; `C` stays on the backup branch). Then confirm `git status` is clean, `git rev-list --left-right --count origin/main...main` reports `0 1`, and the backup branch exists.

## Decisions

- The 128 stale files take main's version: they match pre-merge blobs exactly, so main already contains newer work. Nothing has to stay on the backup branch only; the stale copies remain reachable there anyway.
- The 26 MB cleanup archive is committed, because the brief asks for all untracked work outside `.gitignore`. It is local only and never pushed.
- Main moves by building a commit on detached `origin/main` and running `git switch -C main`, not by rebasing or merging, so git can't silently reapply the stale reverts in files that don't conflict. No reset, clean, discard or push is used.

## Report

Report to COO2 with the backup branch name, the SHAs of `C` and `C'`, that nothing stayed only on the backup branch, and a one-line summary: 19 new plan files plus the 2026-12-08 worktree-cleanup scripts, log and archive, while the 128 other staged files were stale pre-merge copies from four merged PRs.
