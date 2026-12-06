# A channel's target branch

The target branch is the branch a channel's merge queue lands on. It is
also the branch the channel's members ship to and start their task
branches from, and the branch the local git agent keeps your checkout in
step with. A repo whose only branch is `master` gets `master` without
anything set.

## Where it is set

It is a field of the **Edit channel** dialog, where a channel's settings
are edited. The desktop app and the terminal UI draw the same dialog.

1. In the channels list, right-click the channel and pick
   **Edit channel**.
2. **Target branch** is the last field, under **Agents run**. Tab or
   Enter moves down to it.
3. Type a branch and press **Save**. Leave it empty to detect the
   branch; the empty field shows what it detects, for example
   `master (origin's default branch)`.

The line under the field says which branch the channel's merge queue
lands on. It also warns when origin has no such branch (on a repo with
no branch yet it says the queue creates it with its first landing), or
when another
channel on the same repo set a different one. The channel's **INFO** tab
shows the branch too, read only, under its project.

A new channel's form (the **+** on the channels list) has no target
branch field yet: a new channel detects its branch, and you set it with
Edit channel afterwards. Project info has no target branch.

## How a channel's setting reaches the queue

The merge queue and the local git worker are per repo (one per common git
dir), not per channel. So are everything else that reads the target:
`git_ship` in any worktree, member worktrees, cloud machines and the
runner. The channel keeps its setting on its own record. The app applies
it to the channel's repo as `aura.target` in the repo's git config, which
all of them read (`event_loop::channel_target` in `aura-app`).

Two channels whose projects are in one repo share that repo's queue, so
they share its target. The most recently updated channel with a setting
wins, and the other channel's form says which branch the shared queue
lands on. Clearing a channel's setting applies another channel's setting
on the same repo if one has it. Otherwise it unsets `aura.target`, and
the branch is detected again. At startup and on the minute sweep the hub
only writes settings and never unsets them. So an `aura.target` you set
by hand (`git config aura.target <branch>`) on a repo no channel sets
stays.

## Which branch wins

`aura_exec_merge_queue::resolve_target` resolves the target, and
everything uses it. The first of these that names a branch wins:

1. **The channel's setting** (`aura.target`).
2. **`target` in `.aura/merge-queue.toml`**, as committed on the repo's
   default branch (the local branch, else `origin/<default>`).
3. **The remote's default branch**: what `origin/HEAD` points at, else
   whichever of `main` and `master` the repo has (`main` when it has both).
4. **`main`**.

The channel's setting wins over the config file because it can be set
before anything lands. A config file that names the target is itself
work waiting in the queue, and the queue couldn't land it while it
merged into a branch that doesn't exist.

A clone has `origin/HEAD` already. A repo whose `origin` was added by
hand doesn't. The hub learns it with `git remote set-head origin --auto`
when it opens the repo's queue, starts its local git worker, or reads a
channel's target. It asks at most once every 10 minutes per repo.
Resolving the target itself never touches the network.

## A changed target takes effect without a restart

The queue's integrator is a `TargetFollower`. It resolves the target
again on every turn of the processor (about every 15 seconds) and lands
on the new branch from then on.

When the target changes, the queue drops what held it on account of the
old target: a hold such as "origin has no branch main to merge onto", a
broken target, and the entries parked behind it. A hold you made by hand
stays until you resume it. A run already under way finishes on the
target it started with.

Saving the channel form doesn't wait for that turn. It writes the
setting and has the repo's queue follow at once. It also gives the cloud
runner the new target and restarts the local git worker on it.

## Cloud machines and the runner

A cloud machine's workspace gets the hub's target as its own
`aura.target` when the machine is placed, so `git_ship` there merges
into the branch the hub's queue lands on. A machine placed before the
target changed keeps the old one until it is placed again.

The runner's clone gets the target when it is cloned or fetched at start.
An edit writes the new target there too (best effort; a failure is
logged), and the runner's queue follows it on its next turn.

## A repo with no main yet

A project whose GitHub repo is empty has no target branch to land on.
Nobody needs to push one by hand: the merge queue creates it with the
first entry it lands.

1. **Members start anyway.** A member's checkout or cloud clone of a
   repo with no commit at all starts at the **start commit**: an empty
   tree with the message `Start`, made the same way everywhere, so it has
   the same id on every machine (`aura_exec_merge_queue::start_commit`).
   Every member's branch shares that root. Making it writes two git
   objects and no ref, so the user's folder keeps its unborn branch. A
   repo with commits only in the user's folder (a first commit made
   there, never pushed) starts members from that branch, so they carry
   those commits. `git_start_task` and `git_ship` work while origin has
   no target: the first starts from `HEAD` (or the start commit), and
   the second skips its pull.
2. **A first commit made on `main` ships from the agent's branch.** A
   clone of an empty repo checks out an unborn `main`, and an agent's
   first commit often lands there. While origin has neither that branch
   nor the target, `git_ship` from `main` (or `master`, or the target)
   checks out the agent's own `aura/<task>-<code>` branch at `HEAD`
   (at the start commit when `HEAD` has no commit yet), keeping the
   uncommitted work, and ships that branch. With no `task` given the
   branch is `aura/first-commit-<code>`; `<code>` is the machine's
   pinned agent code, else `agent`.
3. **The queue creates the target.** When the target's fetch finds the
   branch missing and the remote has no branch other than agents'
   `aura/...` ones, the remote is unstarted. The queue runs the checks
   the entry's own `.aura/merge-queue.toml` sets (else the inferred ones)
   on the entry's head in its own worktree. If they pass, it pushes that
   head to `refs/heads/<target>`, unforced and fenced on the landing
   lease. On GitHub it then makes the target the repo's default branch,
   since GitHub made the first branch pushed, an agent's, the default.
   The entry's detail reads `created main on origin, which had no branch
   to merge into yet; ...`, and its run record has `created_target`
   set and no base. A failing check fails the entry and creates nothing.
4. **Every later entry lands as usual**, merged with the new target.

Members never push the target, and nothing commits, pushes or creates a
branch in the user's folder: the queue fetches into its own refs, checks
in its own worktree and pushes from there. A queue with no remote (local
entries) never creates a branch.

Once origin has the target, nothing changes from before: `git_ship`
from `main` is refused before it commits (`` `main` only changes through
the merge queue ``), `git_push` to `main` is refused, and no push is
ever forced. The same holds without an `origin`, or when origin can't be
reached to tell.

### Decision: the queue pushes the first main, not git_ship

Two designs could get an agent's first commit onto an empty repo's
`main`: let `git_ship` push `main` when the remote has none, or have
the merge queue create `main` from the first branch it lands. The queue
does it. It runs the entry's checks first, pushes unforced and fenced on
the landing lease (so two members can't both create `main`), and only on
a remote with no branch but agents'. Letting `git_ship` push `main`
would add a second path that writes the protected branch, skip the
checks, and race other members. So `git_ship` only gets out of the way:
it moves the work off `main` onto the agent's branch (step 2), and the
rule that no agent pushes `main` has no exception.

A remote that lacks the target but has another branch (`master`,
`develop`, a mistyped target) is not unstarted. There the queue holds
with "origin has no branch main to merge onto, and it has other
branches, so the queue won't create it; set the channel's target
branch", since a target made next to real history would split it. An
agent branch that GitHub made the default is never read as the target:
`origin/HEAD` pointing under `aura/` is ignored.
