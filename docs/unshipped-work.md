# Members' unshipped work survives machine changes

A member's work used to become durable only when it shipped it
(`git_ship`, then the merge queue). Aura could move a session, change
its placement, replace or reap its cloud machine, archive it or clean up
its worktree without looking for, saving or carrying over what it had
not shipped. In channel #the-grid, RUS515 lost about 1.5 hours of Phase 3
that way: committed on `aura/pq-phase-3-identity-crypto-4b9c4426`, never
pushed, left in the old worktree when its session moved.

This document holds the user's requirements, the design that meets them
and the decisions taken on the way. Code: `aura-exec-tools`
`git_tool/checkpoint/` (the git side), `aura-engine-cloud` `hub/checkpoint.rs`
(cloud machines), `aura-app` `event_loop/checkpoints/` (the service, the
guards, restores and what coordinators see), `aura-cli` `aura node
checkpoint|restore`.

## Interpreting a completion report

In C009, ENG73 ran a Vercel CI skill command that printed instructions. It reported no edit or new commit and pushed branch tip `02adadc`. The harness saved `d6807bda` under `refs/aura/wip`, reporting zero commits ahead and one changed file. Then q18 tested the branch and reported it landed. These observations refer to different Git objects: q18's result applies to the branch, not the file in the checkpoint. The report alone does not establish what that file contained.

Use the target's history to decide whether there is a branch tip to queue. Use the worktree and checkpoint evidence, independently, to decide whether work remains. A clean, already-integrated tip needs neither a queue entry nor a warning; the same tip with a meaningful uncommitted file needs preservation, not a queue entry for the old commit. A previously committed but not yet integrated tip can still need the queue even when this turn created no commit.

## Requirements

Goal: losing work to a machine change costs at most a few minutes,
never a whole phase. No transition destroys unsaved work silently.

**R1. Automatic checkpoints to the remote (must)**

- R1.1 Push each member's working state to the project's remote under a
  private ref namespace, `refs/aura/wip/<member-id>/<branch>`. The
  member's real branch is not touched and no PR is opened.
- R1.2 A checkpoint captures every commit on the member's branch, a
  snapshot commit of uncommitted tracked changes, and untracked files
  that are not ignored.
- R1.3 Triggers: after every commit the member makes; at the end of every
  member turn; before any transition in R2; on a timer while the member
  works (default every 10 minutes, configurable per project).
- R1.4 Respect `.gitignore` and run the same secret scan as shipping. A
  checkpoint holding a likely secret is stored but flagged, and the
  coordinator is told.
- R1.5 A failed push (auth, network, size) is retried with backoff; after
  N failures the member is marked "work at risk" (R4).

**R2. Guard every destructive transition (must)**

- R2.1 Before each of these, check for commits not on the remote and for
  uncommitted or untracked changes, then checkpoint them: session moves
  to another machine; placement change (local to cloud, cloud to cloud);
  cloud VM replaced, reaped or idle-stopped; worktree cleaned up; member
  archived; member stopped; project re-cloned.
- R2.2 If the checkpoint can't be confirmed on the remote, a move, a
  replace or a destroy is blocked. It goes ahead only with explicit
  `accept_loss` from the user, the same rule `cloud_replace` follows.
  An archive is the exception: it is the decision of whoever archives,
  user or coordinator, so it is never blocked and never asks. The
  checkpoint is still tried first, and what it could not save is said
  afterwards, to whoever archived, in the member's chat and in its
  channel (see "Archiving never needs the user").
- R2.3 Crashes and lost machines can't be guarded; R1's timer limits the
  loss to one checkpoint interval.

**R3. Automatic restore on the new machine (must)**

- R3.1 When a member starts on a new machine or worktree, fetch its latest
  checkpoint and restore the branch, uncommitted changes and untracked
  files exactly, before its next turn begins.
- R3.2 The member is told in its context that its work was restored, from
  which checkpoint and time.
- R3.3 If the checkpoint is newer than what the member last reported, the
  restored state wins and the member is told about the difference.

**R4. Visibility (must)**

- R4.1 `get_agent_state`, `channel_tasks` and the members list show per
  member: commits ahead of the remote, dirty files, time of the last
  confirmed checkpoint.
- R4.2 A member is marked "work at risk" when its last confirmed
  checkpoint is more than 30 minutes old (configurable) while it has
  changes. Shown in `<members_now>` for the coordinator and in the UI.
- R4.3 When a member reports a task finished, Aura checks for itself that
  the branch state is on the remote rather than trusting the member.

**R5. Recovery window (should)**

- R5.1 Worktrees and VM disks of archived, moved or replaced members are
  kept 7 days (configurable) before deletion.
- R5.2 A coordinator tool, `recover_work(member)`, lists a member's
  checkpoints and kept worktrees and restores one onto a branch.

**R6. Coordinator and member tools (should)**

- R6.1 `checkpoint_now(member)` forces a checkpoint and returns once
  confirmed.
- R6.2 `unsaved_work()` lists every member in the channel with commits or
  changes not checkpointed.
- R6.3 Members get a `git_checkpoint` tool: like `git_ship` but only
  saves, no PR, no merge queue entry.

**R7. Cleanup and limits (should)**

- R7.1 Checkpoint refs for a branch are deleted once that branch lands
  through the merge queue **if the landed head covers the checkpoint**, or a set time after the member is archived.
- R7.2 Per-checkpoint size limit (default 100 MB). Above it, commits are
  still checkpointed but large untracked files are skipped and what was
  skipped is recorded.
- R7.3 Writes to `refs/aura/wip/*` don't trigger CI and don't show as
  branches in the forge UI where the forge supports that.

**R8. Audit (could)**

- Every checkpoint, failed checkpoint, blocked transition, restore,
  `accept_loss` and archive that went ahead with work unsaved is written
  to the member's app log (`member_log source=app`), with the commit
  SHAs involved.

**Non-goals:** changing how shipping or the merge queue works; saving
agent conversation or memory state; recovering work already lost.

**Acceptance tests:** (1) session move: 3 local commits and 2 modified
files move to a new cloud machine and arrive with the same branch tip,
files and a note in context; (2) failed push blocks teardown: with bad
credentials a VM replace is refused and the unsaved work listed, and
goes ahead only with `accept_loss`; an archive goes ahead and lists the
unsaved work in its answer, the member's chat and the channel; (3) crash: a VM killed
with no warning restores from a checkpoint at most 10 minutes old; (4)
ignored files are never checkpointed and a planted fake key is flagged;
(5) a member with changes and no checkpoint for more than 30 minutes shows
"work at risk" in `<members_now>`; (6) after the branch lands its
`refs/aura/wip/...` refs are removed; (7) an archived member's worktree
can be restored with `recover_work` within the 7-day window.

## Archiving never needs the user

Archiving a member is the decision of whoever archives it. Nothing asks
a second time: not the agent menu (no `y`), not `/archive` (no second
ask), not `manage_members` (`archive` has no `accept_loss`, and a
coordinator archives alone). Every archive runs the same four steps
(`checkpoints/unsaved.rs`, `checkpoints/archive.rs`,
`cloud/recall_home.rs`).

1. **Save.** Each member in the archived subtree is checkpointed, a
   sleeping machine woken for it.
2. **Archive.** It goes ahead whatever the checkpoint came to.
3. **End the machine.** A cloud member's work is copied home and its
   machine destroyed. When the copy home fails (no route reaches the
   machine, its node refuses), the machine ends anyway, by the path
   `/cloud destroy` takes: the records and commits that can still be
   fetched are kept, and the machine is set aside, hibernated, for the
   recovery window when no confirmed checkpoint covers its work and the
   provider can keep it (`keep_machines`). A managed slot can't be set
   aside, so it is released.
4. **Report.** What no checkpoint holds is said, never asked about:

| What happened | Who hears it |
|---|---|
| The checkpoint failed, or couldn't read the workspace | `manage_members` answers `archived; not saved: …`; the member's chat and a post under its name in the channel say "Archived with work not saved: …", naming the commits and files, and where they still are |
| A confirmed checkpoint left untracked files out (too large, or refused by the remote) | The same, naming the files |
| The machine couldn't be copied home and its work wasn't on the remote | The member's chat, a post in the channel and a notice to the coordinator say which machine, what it held, and whether it is kept for recovery or gone |
| The machine couldn't be ended either | The same, saying it is still there and why |

Unsaved work of a local member is not lost by the archive: its worktree
and branch stay (R5.1), and unarchiving it or `recover_work` brings it
back. Unsaved work on a cloud machine survives when the copy home
works, or when the machine is kept. It is lost only when neither the
checkpoint, the copy home nor the keep works, and then the report says
so. Each of these also leaves a line in the member's app log (R8).

A member that says its own task is done is different: the app, which
archives it then, keeps it while its work isn't on the remote (R4.3).
Its coordinator can archive it at once.

## Archiving members on old cloud machines

A previous `checkpoint_failed` is a record of the last attempt, not a verdict: archive checks the workspace again. If the machine's installed Aura does not recognize `node checkpoint`, the hub runs a compatible cloud build beside it. There is no per-machine update or node restart. A successful checkpoint clears the failure, and the archive then answers plain `archived`, including when the remote checkpoint holds work not yet shipped.

If the hub cannot supply that build, or the provider reports `VM not found`, the archive still goes ahead and its answer explains why Aura could not read the workspace. A merged branch does not prove that the machine held no later edits, so that is reported as work not saved rather than assumed clean.

## How it was before

Only `cloud_replace` looked for unsaved work (`CloudHub::unsaved_work`,
`git status` and `git log --not --remotes` over boxd exec, then
`loss_gate`, which refuses unless `accept_loss`). `/cloud destroy` and
`/local force` only asked twice; archiving destroyed machines and removed
worktrees that held no *uncommitted* work, unpushed commits or not; idle
sleep checked nothing. Placement scripts started a branch at
`origin/<target>` when origin lacked it, which is the reset that wiped
members' unpushed branches.

## The checkpoint

A checkpoint is one commit S pushed to
`refs/aura/wip/<member hex>/<branch>` (`detached` for a detached HEAD).

- **Parents.** S's first parent is HEAD, so every commit on the branch is
  in it. Its second parent is the previous checkpoint R of that ref when
  there is one: every push is a fast-forward, no older checkpoint ever
  becomes unreachable, and the second-parent chain lists a member's
  checkpoints.
- **Tree.** The working tree, built in a scratch index (a copy of the real
  index, `<git dir>/aura-checkpoint-<pid>.index`) with `git add -A`:
  tracked changes and untracked files `.gitignore` doesn't exclude. The
  real index, HEAD and branch are never touched.
- **Size limit.** When the changed and untracked files pass the limit
  (default 100 MB), the largest untracked files are left out until the
  rest fits; commits are always in. What was left out is recorded.
- **Message.** Trailers `Aura-Member`, `Aura-Branch`, `Aura-Head`,
  `Aura-Time`, and the skipped and flagged paths. Never file contents.
- **Push and confirm.** `git push origin S:<ref>`. A rejection because
  another push moved the ref is read again and retried; transient
  failures retry after 2, 10 and 30 seconds; auth, size and
  push-protection failures fail at once, each with a kind (`auth`,
  `network`, `size`, `secret_rejected`, `other`). A checkpoint is
  confirmed only when `git ls-remote` shows the ref at S. The workspace
  then keeps `refs/aura/checkpointed/<member>/<branch>` at S, so an
  unchanged state is a no-op without the network.
- **Regress check.** When R's head isn't in HEAD's history (the branch
  was reset), the push still goes with R as second parent, and the report
  says `regressed`. Nothing is lost; the restore keeps the newest.
- **Secret scan.** See Decisions. A match is stored but flagged; the
  coordinator is told once per newly flagged file.

## The restore

Fetch the member's `refs/aura/wip/<member>/*`, pick the newest by its
`Aura-Time`. P is S's first parent, T its tree.

- HEAD is P and the working tree is T: nothing to do.
- P is in HEAD's history and HEAD has moved past it: the workspace is
  newer, nothing changes.
- The workspace has uncommitted changes of its own: nothing is
  overwritten; the restore is refused and the checkpoint stays.
- Otherwise the checkpoint wins (R3.3). Local commits that nothing else
  holds are kept at `refs/aura/displaced/<branch>`. Then `checkout -B
  <branch> P`, `read-tree -u --reset T`, `reset -q P`: the branch tip is
  P, and the working tree holds the saved uncommitted and untracked
  files exactly, unstaged.

The report gives the checkpoint, its time, the commits and files
restored, and the head it replaced. The member's next turn opens with it.

## Where the code runs

- One implementation, `aura-exec-tools` `git_tool/checkpoint/`, next to
  the other git mutations (`docs/invariants.md` §1). The executor's
  allowlist gains the plumbing it needs.
- **Local members:** the app calls it on the member's worktree.
- **Cloud members:** the hub runs `aura node checkpoint|restore --member
  <hex>` in `/workspace` over boxd exec, which needs no node and works on
  a stuck one. It prints one `aura-checkpoint: {json}` line. A machine
  whose build lacks the subcommand counts as unconfirmed, which blocks.
- **Cloud members on managed machines:** the workspace there has no
  `origin` and no credential, and the hub has no shell on it. The hub
  reads the member's branch tip and working tree off the machine into
  the project on the user's computer and pushes the checkpoint from
  there with the user's own git credentials (`checkpoint_carried`;
  `repos/aura-harness/docs/managed-member-slots.md`, "Checkpoints from a
  managed machine"). The checkpoint is the same commit at the same ref.
  Only refs of Aura's own are written in the project; its branches,
  index and files are never touched.
- **Never the user's checkout:** only channel members' worktrees and
  their machines are checkpointed.

## Transitions and their guards

| Transition | Guard |
|---|---|
| `cloud_replace` (coordinator), Replace machine (user) | Checkpoint first; if it can't be confirmed, today's `unsaved_work` + `loss_gate` (`accept_loss`) |
| `/cloud destroy`, `/local force` | Already a second ask; a checkpoint is tried first and the console says whether it was saved |
| `/local` (recall) | Checkpoint before the recall |
| `/cloud` (local to cloud) | Checkpoint the worktree; a failed save is refused once, a second `/cloud` within 10 minutes accepts the loss |
| Idle sleep | Best-effort checkpoint (sleep keeps the disk) |
| `manage_members archive` | Checkpoint in the tool; never refused, the answer names what wasn't saved |
| `/archive`, the Archive button and menu item (user) | Checkpoint, then archived on the one ask; the chat and the channel name what wasn't saved |
| Recall on archive | Checkpoint before the recall; a copy home that fails ends the machine as `/cloud destroy` does (kept for recovery when its work is unsaved) and is reported |
| A member archived when its task is done (R4.3) | Aura checks the branch is on origin and the tree clean, or a confirmed checkpoint covers it; otherwise it stays, a checkpoint runs, the coordinator is told |
| Worktree clean-up | A worktree whose state no confirmed checkpoint covers is kept |
| `manage_members stop` | Destroys nothing; the turn end checkpoints |
| Project re-clone | Aura has none; any new workspace restores |

## Configuration

`.aura/checkpoints.toml`, committed in the project, all optional:

```toml
interval_minutes = 10        # timer while a member works
at_risk_minutes = 30         # "work at risk" after this long unsaved
max_checkpoint_mb = 100      # per-checkpoint size limit
keep_days = 7                # recovery window (phase 2)
failures_before_at_risk = 3  # failed pushes before "work at risk"
keep_machines = "unsaved"    # machines kept for keep_days: unsaved, all, none
```

## Decisions

- **Secret scan.** Aura's shipping runs no secret scan of its own; GitHub
  push protection is the only one, and it applies to these pushes too.
  The checkpoint scanner therefore matches strong token formats only
  (`sk-`, `gh*_`, `github_pat_`, `AKIA`, `xox*-`, `AIza`, PEM private
  keys) in files changed against the newest commit on a remote, skipping
  binary files and files over 1 MB. A match is stored and flagged; a
  push-protection rejection is retried once without the flagged
  untracked files, which are recorded as skipped.
- **Per-project settings** in the committed `.aura/checkpoints.toml`,
  defaults from the requirements.
- **A restore never overwrites:** a dirty workspace refuses it, diverged
  local commits go to `refs/aura/displaced/*` first.
- **A restore can't be undone by a reset:** cloud restores run at the end
  of the placement, after every placement script, and checkpoint chains
  keep the older state reachable even if a reset happened later.
- **Idle sleep keeps the disk**, so its checkpoint is best effort and
  never blocks the sleep.
- **The book is not persisted.** Each member is checkpointed once per app
  run, which refills it.
- **Old builds checkpoint with the hub's build beside them.** A machine
  keeps the aura its snapshot had until its node is updated, which waits
  for a moment no turn runs there, so a member that works without a
  break could have no checkpoint for hours (seen live: "unrecognized
  subcommand 'checkpoint'"). When the installed aura lacks the
  subcommand, the hub puts its own cloud build at
  `/var/tmp/aura-checkpoint-<digest>` (once per build, fetched or
  uploaded as an update's is, under the agent's update lock, checked to
  start) and runs the checkpoint or restore with it. Nothing restarts and
  the installed aura is left alone. Only when the hub has no cloud build,
  or the machine can't take it, is the checkpoint unconfirmed; its
  moves and replaces then need `accept_loss` until the node updates, and
  its archive reports the work as not saved.
- **Refs on a remote that refuses them** are not cleaned up locally:
  there is nothing to clean.
- **Which machines are kept** (`keep_machines`). By default only a
  machine destroyed without a copy (`/cloud destroy`, `/local force`, a
  `cloud_replace`, an archive whose copy home failed) whose member's work no confirmed checkpoint covers:
  then the loss was accepted or the checkpoint failed, and the disk may
  be all there is. A confirmed checkpoint already holds the work, and a
  recall (`/local`, archive) copies it home into a worktree R5.1 keeps,
  so those machines are destroyed as before. `all` keeps every machine
  destroyed without a copy; `none` keeps none.
- **What a kept machine costs.** It is hibernated, so boxd bills its
  disk only, and boxd deletes it at the end of the window by its own
  timer (`SetDeleteAfter`), whether or not Aura runs then. Its cost is
  no longer followed in the member's ledger after the keep row.

## Acceptance tests

| Test | Where | How |
|---|---|---|
| 1 Session move | `git_tool/checkpoint/tests` with a bare remote | Automated |
| 2 Failed push blocks | Core test with a bad remote; guard tests (a move is blocked). An archive goes ahead and reports: `event_loop/checkpoints/tests/archive.rs` (a coordinator's archive of a member whose machine can't be read), `event_loop/tests/archive_unsaved.rs` (the user's one ask; a machine that can't be copied home is kept and reported) | Automated |
| 3 Crash | Book on a fixed clock; restore takes the newest checkpoint | Automated in parts; a real VM kill by hand |
| 4 Ignored and secret | Snapshot and scan tests | Automated |
| 5 Visibility | `members_now` on a fixed clock | Automated |
| 6 Cleanup | `checkpoint/tests/history.rs` (a landed branch's refs deleted, another branch's kept, then a member's); `event_loop/checkpoints/tests` (only landings after the first look, once each) | Automated |
| 7 Recovery | `checkpoint/tests/history.rs` (checkpoints listed newest first; an older one recovered for another member is what its restore brings back); `coordinator_view/work/tests.rs` (`recover_work` lists a member's checkpoints, refuses an unknown pick, and a picked one becomes another member's newest); `event_loop/checkpoints/tests` (the 7-day window, its boundary, no window and a huge one) | Automated |
| R6 Tools | `coordinator_view/work/tests.rs` (only a coordinator; `unsaved_work` lists a member until `checkpoint_now` confirms its work on origin); `checkpoint/tests/tool.rs` (`git_checkpoint` saves to the caller's `refs/aura/wip/...` ref, no branch, then answers `unchanged`; no caller, no save) | Automated |
| R5.1 Kept machines | `aura-engine-cloud` `hub/tests/kept.rs` (renamed, labeled, set to be deleted, hibernated; untouched by the orphan sweep and a new machine; a refused keep destroys; its work saved into another member, woken and hibernated again); `coordinator_view/work/tests.rs` (`recover_work` lists one and picks it); `event_loop/checkpoints/tests` (`keep_machines` decides) | Automated; a real boxd keep by hand |
| R8 Audit | `member_log/tests.rs`: checkpoint and failure lines, a refused transition, an accepted loss, a restore, an archive that went ahead with work unsaved and a recovery each carry the member and commit ids where `member_log source=app` finds them | Automated |

## Phase 2 (R5 to R8)

- **R5.1 Recovery window.** Archiving no longer removes a member's
  worktree. `worktrees::release_archived` (at startup and once a day)
  removes those archived longer than `keep_days`, when clean, as before.
  Cloud VM disks are kept too, since the finishing phase (see "Kept
  machines" below).
- **R5.2 `recover_work(member, pick?, into?)`** (coordinator and lead):
  lists the member's checkpoints (every ref's second-parent chain,
  fetched into the project folder, which only gains `refs/aura/wip/*`)
  and its kept worktree. `pick` (a checkpoint sha prefix, or
  `worktree`) becomes the newest checkpoint of `into` (default the
  member; `adopt` chains it onto that ref), which then restores: an idle
  cloud member at once, a local one before its next turn.
- **R6.1 `checkpoint_now(member)`** answers once confirmed, or with the
  unsaved work and why. **R6.2 `unsaved_work()`** lists members with
  work no confirmed checkpoint covers, or not checked yet. **R6.3
  `git_checkpoint`** is a member tool (`aura-exec-tools`) for the
  caller's own id; it is no push tool (`GIT_REMOTE_TOOL_NAMES`), so the
  queue never takes it, and an outdated cloud node is held back from it
  like the other commit tools.
- **R7.1** A landing (the queue service's `tell_coordinators`) deletes
  only those `refs/aura/wip/*/<branch>` whose branch tip is in the landed history and whose snapshot adds no files or edits beyond that tip. The deletion is conditional on the checked SHA, for
  landings after the app's first look at the queue; once a day the refs
  of members archived longer than `keep_days` are deleted. A cloud
  machine's own local ref can outlive its remote one; it only marks an
  identical later state `unchanged`.
- **R7.2** is covered by phase 1's size limit test. **R7.3** GitHub runs
  no Actions for pushes to non-branch refs unless a workflow names them,
  and lists no `refs/aura/*` as branches; another forge may need its CI
  told to ignore `refs/aura/*`.

## Finishing R5 to R8

What the two phases left, checked against the requirements:

- **R8 is complete.** Every line names the member (`member = <hex>`) and
  the commits: a checkpoint (`sha`, `head`) or its failure (`head`,
  `ahead`); a transition refused (`transition`, `head`, `ahead`), from
  the guard and from a `cloud_replace` that `loss_gate` refuses; an
  accepted loss, from the guard and a replace; an archive that went
  ahead with work unsaved, from the guard (`transition = archive`, the
  tip and commits the failed checkpoint read) and, when its machine
  couldn't be copied home either, from the recall (`machine`); a
  restore (`sha`, `head`, `replaced`); and a
  `recover_work` pick (`why=recover` on the target with the checkpoint
  it got, and a line naming both members, `from = <hex>`).
- **One recovery window.** `checkpoints::config::past_window` decides
  for both the worktrees `release_archived` removes and the refs
  `sweep_archived` deletes; `keep_days` is capped at 100 years.
- **The tools are tested** end to end (see the table above), no longer
  by hand.

## Kept machines

A member's cloud machine that is destroyed without a copy is kept
instead for its project's recovery window when `keep_machines` says so
(`checkpoints::machine_end`, read after the checkpoint taken before the
destroy). `VmFleet::end` with `MachineEnd::Keep`:

1. renames the machine to `<name>-kept-<hex seconds>` (`RenameVm`), so
   the member's next machine can take its name;
2. labels it `aura.role=kept`, `aura.kept-until=<unix seconds>`,
   `aura.kept-from=<old name>` and its install and agent
   (`UpdateVmLabels`). The orphan sweep and a claim only take
   `aura.role=agent` machines, so neither touches it;
3. has boxd delete it at the end of the window (`SetDeleteAfter`);
4. hibernates it (a failure is logged; boxd still deletes it);
5. drops it from the fleet and writes a `hibernated` row whose reason
   says until when it is kept. The app log line names the member, the
   machine, its old name and the deadline (R8); the console says it.

When step 1, 2 or 3 fails, the machine is destroyed as before: nothing
is left that nobody deletes.

`recover_work(member)` lists the member's kept machines
(`CloudHub::kept_machines`, from boxd's list) next to its checkpoints
and kept worktree. Picking one by name wakes it, runs `aura node
checkpoint --member <into>` in its workspace, which pushes its work as
the newest checkpoint of `into`, and hibernates it again
(`CloudHub::checkpoint_kept`); `into` restores it as any recovery.

