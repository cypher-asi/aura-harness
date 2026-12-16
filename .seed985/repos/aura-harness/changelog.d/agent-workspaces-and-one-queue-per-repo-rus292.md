### Agent workspaces of their own, one merge queue per repo

##### Fixed

- A local channel member's workspace under `<data dir>/worktrees/<id>`
  is always a git worktree of its own. A folder there that lost its
  `.git` (emptied after the member was archived, or left by a failed
  remove) resolved to the user's own checkout on `main`, so `git_ship`
  there committed and pushed whatever sat in that checkout. Opening the
  member's session and restoring it now make such a folder a worktree
  again on its branch; files found in it are moved aside to
  `<id>.stray-<secs>`, never deleted. Nothing re-creates a removed
  member folder any more.
- A member a coordinator spawns with `task` runs its first session in
  its own worktree, not in the coordinator's folder (the user's
  checkout).
- `git_commit`, `git_push`, `git_commit_push`, `git_ship` and
  `git_start_task` refuse a workspace without a `.git` of its own, and,
  for channel agents, the user's own checkout and commits on `main` or
  the queue's target, with an error saying what to do.
- A separate clone of a repo shares that repo's one merge queue and
  cloud runner (matched by `origin`). A second queue restarted the
  runner with a fresh token every two minutes, knocking out the first
  queue's token: hundreds of `401 Unauthorized` errors.
- A landing lease whose commit isn't a lease record no longer holds
  the landing for good: it expires 10 minutes after its commit. Taking
  over an expired lease was already allowed; it is now tested for a
  holder that never released it.
