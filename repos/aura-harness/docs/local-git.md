# The local git agent

When a channel's coordinator runs on your computer but its members work on
cloud machines, their work reaches origin through the merge queue, and your
own checkout falls behind. The local git agent keeps it in step, so you can
review what landed, or a member's branch, locally.

## What it does

- **Main follows what lands.** For every repo with a channel whose
  coordinator runs here, the hub runs one worker. A landing in the repo's
  merge queue wakes it; it also checks every 5 minutes. It fetches origin's
  target branch (the channel's target branch: its setting, else
  `.aura/merge-queue.toml`, else origin's default branch; see
  [target-branch.md](target-branch.md)) and fast-forwards your local branch
  to it.
- **Review a member's branch.** Ask the coordinator to check out a
  member's branch locally. It calls `local_git` `checkout` with the branch;
  the agent fetches it and switches your checkout to it. `checkout main`
  takes the checkout back, and main catches up.
- **A diverged main is recovered.** When your main has commits origin
  lacks and origin has moved on, the commits go onto a new branch,
  `aura/recovered-<target>-<sha8>`, and main is moved to origin's. The
  same checks as a fast-forward apply: no merge or rebase under way, no
  uncommitted change to a file the move changes. Recovery also waits for an
  empty staging area: `reset --keep` would unstage even unrelated edits. The channel is told the
  branch's name; to land the commits, merge origin's main into it and
  ship it. `AURA_LOCAL_GIT_RECOVER=off` leaves a diverged main alone.
- **Leftover member branches are swept.** After each check the worker
  deletes local member branches (`aura/<definition>-<id8>`) that no live
  member owns, no worktree has checked out and origin doesn't have, but
  only those whose every commit another branch or tag also holds, so no
  commit is lost. Each deleted branch is logged with its commit in
  `aura.log`, and the channel gets a note counting them.
- **It says how things stand.** The coordinator sees a `local git` line in
  every turn: in sync, behind, blocked or unavailable, and why. The channel
  gets a short `Local git: ...` note when main moves, when it gets blocked
  for a new reason, when that clears, and on a review checkout. Notes wake
  no model.

A coordinator on a cloud machine gets no worker: its `local_git` tool says
so.

## Stash selected files on request

When you explicitly ask to stash particular files, the coordinator can call
`local_git` with `{"action":"stash","paths":["src/config.rs","notes.txt"]}`.
Paths are relative to the channel worktree root. Name changed, regular tracked
files, not directories, globs, or untracked files. An existing `index.lock`
is left untouched; wait for its owner to finish.

Aura saves a standard Git stash before cleaning the named files. Both saved
snapshots differ from the original `HEAD` only at the named paths: the stash
commit records their working-tree contents, and its second parent records
what was staged. Other files can stay staged; their changes are neither
saved in the stash nor removed from the checkout.

To recover the example files, run these commands from the same worktree root.
Replace `STASH_ID` with the full commit ID from the reply and use exactly the
paths you requested. Save any newer edits to those paths first: restore
replaces their contents rather than merging them.

```sh
git restore --source='STASH_ID^2' --staged -- src/config.rs notes.txt
git restore --source='STASH_ID' --worktree -- src/config.rs notes.txt
```

This restores the original staged and unstaged changes separately, leaves
other paths alone, and keeps the stash. These are manual recovery commands;
`local_git` accepts named actions, not arbitrary commands.

The worker orders stash requests with sync and review; stash also shares a
repository lock with channel relinking and local queue landings. Like Git itself,
it cannot lock out editors: finish editing the named files before asking.

## What it never does

- It never discards or overwrites your work. Main moves by fast-forward,
  or for a diverged main only once its commits are on a branch of their
  own. When uncommitted changes in your checkout touch files the update
  changes, or a merge or rebase is under way, it stops and says which
  files, and moves on once they are committed or stashed. Edits to other
  files are kept as they are.
- Local commits on a main that is only ahead of origin are left alone.
- A review checkout needs a checkout with no uncommitted change to a
  tracked file; a local branch with commits origin lacks is never moved; a
  branch a local member has checked out in its own worktree is not taken
  from it (you are told where it is).
- It never pushes, cleans, automatically stashes or forces anything. Outside the
  explicitly requested stash above (which also reads index entries), its git runner
  allows only `fetch`, `rev-parse`, `rev-list`, `merge-base`, `status`,
  `diff`, `merge --ff-only`, `switch`, `worktree list` and `prune`,
  `for-each-ref` and `remote get-url`, and refuses forcing and discarding
  arguments. Its writes come in fixed shapes only: `branch --no-track` to
  keep a diverged main's commits, `reset --keep` and a compare-and-swap
  `update-ref` to move main after that, and `branch -D` of member
  branches by name (`crates/surface/aura-app/src/local_git/git.rs`).

## When an old task record blocks an update

Older hubs wrote changing task records to `.aura/tasks/<id>.json`. Ignore
rules do not protect files Git already tracks. The TASKS tab now writes to
`AURA_HOME/task-history/<workspace-key>/` (keyed by canonical workspace path),
reads old records without rewriting them, and shows the local record when
both have the same ID. Back up `task-history` with Aura home, not just Git.
Use an Aura home outside your checkout. The follower still stops on a real
collision, including an ignored legacy file that origin is about to add.

To unblock **one** record, use the upgraded CLI on the machine with the
checkout and the same Aura home as its hub. Stop writers (including the old
hub and follower), finish any Git operation, and keep exclusive access through
the repair. Use the directory containing `.aura/tasks`, including for a
project nested inside a repository. The ID is the filename without `.json`.

```sh
aura migrate task --workspace /path/to/project --id RECORD_ID
# Review the paths. Only then repeat with --apply:
aura migrate task --workspace /path/to/project --id RECORD_ID --apply
```

Preview changes nothing. Apply archives the exact working bytes in the
store's `originals/` directory before restoring the tracked working file
from the unchanged index, or removing the archived untracked file. It
never stages anything, moves a ref, or runs the follower. Keep the archive;
it is separate from the active task record. If the upgraded app has already
written a valid active record with the same ID, migration keeps that file
unchanged even when its bytes differ. Otherwise it creates the missing active
record from the legacy bytes. A malformed or wrong-ID active record blocks
migration rather than being overwritten.
If the path is staged, unmerged, not an ordinary matching record or otherwise
ambiguous, leave it in place and resolve it as user work. Inspect both
`git diff --cached -- <path>` and `git diff -- <path>`; don't reset or clean
the checkout. When writers resume, the normal follower can fast-forward if
no other conflict remains.

## Running it

- It starts with the hub's event loop and is refreshed every minute; a
  worker that died is started again then. It isn't a member, so nothing
  archives it.
- The repo needs an `origin` remote that `git fetch` can reach with your
  own git credentials (it never prompts). Three failed fetches in a row
  show as unavailable.
- Your checkout is the repo's main worktree. With two channels on one repo
  in different worktrees, one worker serves both, in the main worktree.
- `AURA_LOCAL_GIT=off` turns it off. `AURA_LOCAL_GIT_RECOVER=off` keeps
  it from recovering a diverged main.

## Code

- `crates/surface/aura-app/src/local_git/`: the git side (guarded runner,
  reading the repo, the sync decision, review checkouts, the state).
- `crates/surface/aura-app/src/event_loop/local_git/`: the hub side (which
  repos get a worker, the worker loop, notes and the `local_git` tool).
