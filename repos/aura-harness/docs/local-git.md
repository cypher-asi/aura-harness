# The local git agent

When a channel's coordinator runs on your computer but its members work on
cloud machines, their work reaches origin through the merge queue, and your
own checkout falls behind. The local git agent keeps it in step, so you can
review what landed, or a member's branch, locally.

## What it does

- **Main follows what lands.** For every repo with a channel whose
  coordinator runs here, the hub runs one worker. A landing in the repo's
  merge queue wakes it; it also checks every 5 minutes. It fetches origin's
  target branch (`main` unless `.aura/merge-queue.toml` names another) and
  fast-forwards your local branch to it.
- **Review a member's branch.** Ask the coordinator to check out a
  member's branch locally. It calls `local_git` `checkout` with the branch;
  the agent fetches it and switches your checkout to it. `checkout main`
  takes the checkout back, and main catches up.
- **It says how things stand.** The coordinator sees a `local git` line in
  every turn: in sync, behind, blocked or unavailable, and why. The channel
  gets a short `Local git: ...` note when main moves, when it gets blocked
  for a new reason, when that clears, and on a review checkout. Notes wake
  no model.

A coordinator on a cloud machine gets no worker: its `local_git` tool says
so.

## What it never does

- It never discards or overwrites your work. Main moves only by
  fast-forward. When uncommitted changes in your checkout touch files the
  update changes, or a merge or rebase is under way, it stops and says
  which files, and moves on once they are committed or stashed. Edits to
  other files are kept as they are.
- Local commits that are not on origin (ahead or diverged) are left alone.
- A review checkout needs a checkout with no uncommitted change to a
  tracked file; a local branch with commits origin lacks is never moved; a
  branch a local member has checked out in its own worktree is not taken
  from it (you are told where it is).
- It never pushes, resets, cleans, stashes or forces anything. Its git
  runner allows only `fetch`, `rev-parse`, `rev-list`, `merge-base`,
  `status`, `diff`, `merge --ff-only`, `switch`, `worktree list` and
  `remote get-url`, and refuses forcing and discarding arguments
  (`crates/surface/aura-app/src/local_git/git.rs`).

## Running it

- It starts with the hub's event loop and is refreshed every minute; a
  worker that died is started again then. It isn't a member, so nothing
  archives it.
- The repo needs an `origin` remote that `git fetch` can reach with your
  own git credentials (it never prompts). Three failed fetches in a row
  show as unavailable.
- Your checkout is the repo's main worktree. With two channels on one repo
  in different worktrees, one worker serves both, in the main worktree.
- `AURA_LOCAL_GIT=off` turns it off.

## Code

- `crates/surface/aura-app/src/local_git/`: the git side (guarded runner,
  reading the repo, the sync decision, review checkouts, the state).
- `crates/surface/aura-app/src/event_loop/local_git/`: the hub side (which
  repos get a worker, the worker loop, notes and the `local_git` tool).
