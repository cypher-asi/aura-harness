### Channels and the merge queue scale to hundreds of agents

##### Added

- Leads: a coordinator can `assign` a large part of a channel's work, named by its paths,
  to a new member started from the new built-in `lead` agent. The lead runs that part with
  members of its own, as a coordinator does. Its members report to it and reach only it and
  each other. The coordinator follows each lead by one line of `<members_now>` saying how
  many work under it. Its rules have it split work of more than about eight independent
  pieces this way.
- A todo can name the paths it changes (`paths` in `todo_write`). One whose paths overlap
  those of a todo in progress waits for it, and `<open_todos>` says so instead of
  "nobody on it", so two members aren't started on the same files.
- `pipeline = N` in a repo's `.aura/merge-queue.toml` has its merge queue check up to N
  batches at once, each in a worktree and build cache of its own. It lands every batch up
  to the first one that fails in one push, then narrows that one down as before. With
  checks that rarely fail, N batches land about N times as fast.
- `preship = "<command>"` in a repo's `.aura/merge-queue.toml` has `git_ship` run that
  check on the branch merged with the target before it pushes. A branch that fails is not
  pushed, and the agent is told what failed, so the queue fails fewer entries.
  `AURA_PRESHIP=0` skips it.
- Set `pipeline` or `preship` in a repo only once every hub and merge queue runner working
  on it has this version: older ones refuse a merge queue config with keys they don't
  know, which stops their queue.

##### Changed

- A coordinator's `<members_now>` and `<channel>` block list only the members it runs, not
  the members its leads run.
- `git_ship` is no longer cut off by the 120-second limit on a tool call, since its
  pre-ship check can run for longer.

##### Fixed

- The merge queue's cloud runner moves onto each new hub build as soon as no run is under
  way there. Before, after one upgrade it stayed on its old build for 6 hours, however many
  newer builds the app was restarted on. The 6 hours now apply only to retrying a build
  that didn't take.
