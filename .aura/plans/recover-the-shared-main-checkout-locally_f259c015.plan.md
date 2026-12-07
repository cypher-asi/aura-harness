---
name: Recover the shared main checkout locally
overview: Route recovery to a session authorized to operate on the actual main worktree. No member-branch change or remote update can repair that checkout’s index.
created_at: 2026-12-07T18:04:25Z
author: 21f4cbab688fe81dbd10d2b0ed85c7216b958e274b73ef54c2aaf216654a30b2
machine: local
todos:
- id: route
  content: Route execution to a session authorized for the shared main checkout.
  status: in_progress
- id: preserve
  content: Identify the operation and verify a recoverable local snapshot.
  status: pending
- id: resolve
  content: Reconcile compatible edits and isolate any decision requiring the user.
  status: pending
- id: verify
  content: Verify the index, preserved edits and local sync path without pushing.
  status: pending
---

# Recover the shared main checkout locally

Route recovery to a session authorized to operate on the actual main worktree. No member-branch change or remote update can repair that checkout’s index.

## Todos

- [~] Route execution to a session authorized for the shared main checkout.
- [ ] Identify the operation and verify a recoverable local snapshot.
- [ ] Reconcile compatible edits and isolate any decision requiring the user.
- [ ] Verify the index, preserved edits and local sync path without pushing.

<!-- end of generated header: edit below -->

## Checkout boundary
`git worktree list --porcelain` identifies `/home/n3o/code/aura-harness` as the worktree for `refs/heads/main`. This member session must leave it alone. Do not substitute a branch, ship a change, or attempt recovery through the shared Git directory.

## Preserve the starting state
In an authorized local session with concurrent writers paused, confirm the worktree root and branch. Use `git --no-optional-locks status`, `git ls-files -u`, operation metadata and the reflog to distinguish a merge, rebase, cherry-pick or conflicted stash application. Before modifying anything, take and verify a private filesystem snapshot outside the checkout covering the index, Git objects and operation metadata, tracked files and untracked work, including ignored local edits.

## Reconcile and verify
Compare the base, both index sides and the current working file at each unresolved path. Preserve edits on both sides where compatible; report the path and competing behaviors rather than guessing when incompatible. Complete only the identified operation. Fetch without pushing and test integration with the fetched `origin/main` on a disposable local copy first. Verify `git ls-files -u` is empty, account for staged, unstaged and untracked edits against the snapshot, and report the branch relationship and backup location.
