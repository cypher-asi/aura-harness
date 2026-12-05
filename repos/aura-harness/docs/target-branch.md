# A project's target branch

The target branch is the branch a project's merge queue lands on. It is
also the branch its agents ship to, start their task branches from, and
that the local git agent keeps your checkout in step with. A repo whose
only branch is `master` gets `master` without anything set.

## Where it is set

- **In the app**: right-click the project in the projects list and pick
  **Target branch…**. The input line asks for the branch, with the
  current setting filled in. Press Enter to set it. An empty line clears
  the setting, and the branch is detected again.
- **To see it**: right-click the project and pick **Project info**. The
  **MERGE TARGET** section shows the branch and where it came from, and
  warns when origin has no such branch.
- **From a shell**: `git config aura.target <branch>` in the repo, or
  `git config --unset aura.target` to clear it. The app shows the change
  within a minute.

The desktop app and the terminal UI show the same dialog and menu.

The setting is stored in the repo's own git config (`aura.target`). Every
worktree and member worktree of the repo reads it. Two projects in one
repo share it, as they share the merge queue.

## Which branch wins

`aura_exec_merge_queue::resolve_target` resolves the target, and
everything uses it: the queue, the cloud runner, `git_ship`,
`git_start_task`, the push guard, member worktrees, the local git agent
and cloud machines. The first of these that names a branch wins:

1. **The project's setting** (`aura.target`).
2. **`target` in `.aura/merge-queue.toml`**, as committed on the repo's
   default branch (the local branch, else `origin/<default>`).
3. **The remote's default branch**: what `origin/HEAD` points at, else
   whichever of `main` and `master` the repo has (`main` when it has both).
4. **`main`**.

The setting wins over the config file because the setting can be set
before anything lands. A config file that names the target is itself
work waiting in the queue. The queue couldn't land it while it merged
into a branch that doesn't exist.

A clone has `origin/HEAD` already. A repo whose `origin` was added by
hand doesn't. The hub learns it with `git remote set-head origin --auto`
when it opens the repo's queue, starts its local git worker, or reads its
Project info. It asks at most once every 10 minutes per repo. Resolving
the target itself never touches the network.

## A changed target takes effect without a restart

The queue's integrator is a `TargetFollower`. It resolves the target
again on every turn of the processor (about every 15 seconds) and lands
on the new branch from then on.

When the target changes, the queue drops what held it on account of the
old target: a hold such as "origin has no branch main to merge onto", a
broken target, and the entries parked behind it. A hold you made by hand
stays until you resume it. A run already under way finishes on the
target it started with.

An edit in the app doesn't wait for that turn. It writes the setting,
has the repo's queue follow at once, gives the cloud runner the new
target, and restarts the local git worker on it.

## Cloud machines and the runner

A cloud machine's workspace gets the hub's target as its own
`aura.target` when the machine is placed, so `git_ship` there merges
into the branch the hub's queue lands on. A machine placed before the
target changed keeps the old one until it is placed again.

The runner's clone gets the target when it is cloned or fetched at start.
An edit in the app writes the new target there too (best effort; a
failure is logged), and the runner's queue follows it on its next turn.
