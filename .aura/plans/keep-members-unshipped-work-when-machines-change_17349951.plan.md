---
name: Keep members' unshipped work when machines change
overview: Members' unshipped work gets pushed as checkpoints to private refs on origin (`refs/aura/wip/<member>/<branch>`). Every destructive transition saves a checkpoint first, or goes ahead only with accept_loss. A new machine or worktree restores the latest checkpoint before the member's next turn, and coordinators see who has work at risk. Phase 1 covers R1 to R4. Phase 2 covers R5 to R8. Each phase goes through the merge queue on its own branch.
created_at: 2026-12-06T03:36:06Z
author: b6b7d8a6cf0cc665910a40b1d8c89199e8e1880f281e237ebe03b988698192da
model: claude/claude-opus-5-5
machine: aura-rus565-b6b7
todos:
- id: start-p1
  content: git_start_task for phase 1; write docs/unshipped-work.md with requirements and design
  status: pending
- id: core-snapshot
  content: 'aura-exec-tools checkpoint core: types, ref naming, scratch-index snapshot, size limit, executor allowlist and env'
  status: pending
- id: core-scan
  content: Secret scan module and flagging, with tests for ignored files and a planted key
  status: pending
- id: core-remote
  content: Checkpoint push with retry, backoff, classification, confirm via ls-remote, chain parents and regress flag
  status: pending
- id: core-restore
  content: Restore algorithm and local read, with session-move and reset-to-main tests on a bare remote
  status: pending
- id: cli
  content: aura node checkpoint and restore subcommands printing one JSON line
  status: pending
- id: cloud-hub
  content: CloudHub checkpoint_work and restore_work over exec, plus pre-sleep checkpoint for members, with fake-exec tests
  status: pending
- id: app-book
  content: 'App checkpoints module: config, book with at-risk on a fixed clock, service, observer, triggers at turn end'
  status: pending
- id: app-guards
  content: Guards on replace, destroy, recall, move to cloud, archive paths (accept_loss), worktree release, and the R4.3 check
  status: pending
- id: app-restore
  content: Restore after placement and before a local member's first turn, with the note in the turn preamble and cloud prompt
  status: pending
- id: app-visibility
  content: Work fields in peer_row, channel_tasks, members_now and the AgentSummary row in the terminal UI
  status: pending
- id: ship-p1
  content: Docs, invariants and changelog; fmt, clippy, file size and tests; git_ship phase 1
  status: pending
- id: start-p2
  content: git_start_task for phase 2 off the latest main
  status: pending
- id: p2-retention
  content: R5.1 worktree retention by keep_days and kept machines under accept_loss
  status: pending
- id: p2-tools
  content: R5.2 recover_work, R6 checkpoint_now, unsaved_work and git_checkpoint
  status: pending
- id: p2-cleanup
  content: R7 ref cleanup on landing and after archive, size and namespace tests, R8 audit test
  status: pending
- id: ship-p2
  content: Update the design doc and changelog, run the gates, git_ship phase 2, and report
  status: pending
---

# Keep members' unshipped work when machines change

Members' unshipped work gets pushed as checkpoints to private refs on origin (`refs/aura/wip/<member>/<branch>`). Every destructive transition saves a checkpoint first, or goes ahead only with accept_loss. A new machine or worktree restores the latest checkpoint before the member's next turn, and coordinators see who has work at risk. Phase 1 covers R1 to R4. Phase 2 covers R5 to R8. Each phase goes through the merge queue on its own branch.

## Todos

- [ ] git_start_task for phase 1; write docs/unshipped-work.md with requirements and design
- [ ] aura-exec-tools checkpoint core: types, ref naming, scratch-index snapshot, size limit, executor allowlist and env
- [ ] Secret scan module and flagging, with tests for ignored files and a planted key
- [ ] Checkpoint push with retry, backoff, classification, confirm via ls-remote, chain parents and regress flag
- [ ] Restore algorithm and local read, with session-move and reset-to-main tests on a bare remote
- [ ] aura node checkpoint and restore subcommands printing one JSON line
- [ ] CloudHub checkpoint_work and restore_work over exec, plus pre-sleep checkpoint for members, with fake-exec tests
- [ ] App checkpoints module: config, book with at-risk on a fixed clock, service, observer, triggers at turn end
- [ ] Guards on replace, destroy, recall, move to cloud, archive paths (accept_loss), worktree release, and the R4.3 check
- [ ] Restore after placement and before a local member's first turn, with the note in the turn preamble and cloud prompt
- [ ] Work fields in peer_row, channel_tasks, members_now and the AgentSummary row in the terminal UI
- [ ] Docs, invariants and changelog; fmt, clippy, file size and tests; git_ship phase 1
- [ ] git_start_task for phase 2 off the latest main
- [ ] R5.1 worktree retention by keep_days and kept machines under accept_loss
- [ ] R5.2 recover_work, R6 checkpoint_now, unsaved_work and git_checkpoint
- [ ] R7 ref cleanup on landing and after archive, size and namespace tests, R8 audit test
- [ ] Update the design doc and changelog, run the gates, git_ship phase 2, and report

<!-- end of generated header: edit below -->

## How it works today

Today, work becomes durable only when a member ships it. A cloud member works in `/workspace` on its machine. A local member works in its own worktree, `<data dir>/worktrees/<id>` (`isolation/member.rs`). Only `cloud_replace` checks for unsaved work first: `CloudHub::unsaved_work` (`aura-engine-cloud/src/hub/unsaved.rs`) runs `git status` and `git log --not --remotes` over boxd exec, and `loss_gate` (`coordinator_view/machines/desk.rs`) refuses unless `accept_loss` is set. The other paths have no such check:

- `/cloud destroy` and `/local force` (`cloud/move_anyway.rs`) only ask the user to confirm.
- Recall on archive (`cloud/placement.rs` `on_archive`) copies a patch home and then destroys the machine.
- The archive paths (`agents/handlers.rs` `handle_archive_agent`, `agents/coordinated.rs` `archive`, `agents/finished.rs` `archive_finished`) and worktree release (`agents/worktrees.rs`) check nothing.
- Idle sleep (`hub/mirror.rs` `sleep_idle_machines`) checks nothing.

Placement scripts (`workspace::start_branch`, `resume_or`, `start_from_latest`) start a branch at `origin/<target>` when origin lacks it. That is the reset that wiped members' unpushed branches.

Existing pieces this plan reuses:

- The git gateway in `aura-exec-tools/src/git_tool` (the executor allowlist and the push failure classifiers).
- `CloudHub` exec, and the fake provider's `on_exec` handler for tests.
- The tool-result observer pattern in `factory/observe.rs`.
- `MoveMark`, which queues a member's work while it is held.
- The `Confirms` second-ask map in `move_anyway.rs`.
- The `low_disk` path for row warnings: `subagents/status.rs` to `AgentSummary` to `aura-ui-terminal/src/renderer/channel_side.rs`.
- `peer_row` (`inbox/hooks.rs`), shared by `get_agent_state` and `list_agents`.
- `members_now` (`channels/prompt.rs`) and `member_stages` (`coordinator_view/mod.rs`).

## The checkpoint

A checkpoint is one commit S, pushed to `refs/aura/wip/<member hex>/<branch>`. A detached HEAD uses the branch name `detached`.

- **Parents.** S's first parent is HEAD. Its second parent is the previous checkpoint R when one exists, so every push is a fast-forward and no older checkpoint is ever unreachable. Walking the second parents lists a member's checkpoints (R5.2).
- **Tree.** S's tree is the working tree, built in a scratch index (`<git dir>/aura-checkpoint-<pid>.index`, copied from the real index) with `git add -A`. That covers tracked changes and untracked files that `.gitignore` doesn't exclude.
- **Size limit.** When untracked and changed files together pass the limit (default 100 MB), the largest untracked files are left out with `:(exclude,literal)` pathspecs until the rest fits. Commits are always included.
- **Message.** Trailers record `Aura-Member`, `Aura-Branch`, `Aura-Head`, the time, and the skipped and flagged paths. File contents never go in the message.
- **Push and confirm.** The push is `git push origin S:<ref>`. A non-fast-forward rejection (another machine pushed in between) is read again and retried. Transient failures retry with backoff (2s, 10s, 30s). Auth, storage and size failures fail at once with a kind: `auth`, `network`, `size`, `secret_rejected` or `other`. A checkpoint counts as confirmed only when `git ls-remote` shows the ref at S. The workspace then keeps `refs/aura/checkpointed/<member>/<branch>` = S, so an unchanged tree with the same head is a no-op without network.
- **Regress check.** When R's head isn't an ancestor of HEAD (the branch was reset), the push still goes, R stays its second parent, and the report says `regressed`. The app always restores before the first checkpoint after a placement, so this only marks a mistake. Nothing is lost.
- **Secret scan.** It covers files that changed against the newest commit on any remote, read from disk, skipping files over 1 MB and binary files. It uses strong token formats (`sk-`, `gh*_`, `github_pat_`, `AKIA`, `xox*-`, `AIza`, PEM private keys). A match is stored but flagged. When the forge's push protection rejects the push, it is retried once without the flagged untracked files, and those are recorded as skipped.

The restore fetches all of the member's `refs/aura/wip/<member>/*` and picks the newest. P is S's first parent and T is S's tree.

- If HEAD is P and the working tree is T, the restore only records it.
- If P is an ancestor of HEAD, the local work is newer, and nothing changes.
- If the working tree has uncommitted changes of its own, nothing is overwritten. The restore is refused and the checkpoint stays for `recover_work`.
- Otherwise the checkpoint wins (R3.3). Local commits nothing else holds are kept at `refs/aura/displaced/<branch>`. Then `checkout -B <branch> P`, `read-tree -u --reset T` and `reset -q P` run, which leaves the uncommitted and untracked files exactly as they were saved.

The report gives the checkpoint, its time, the commits and files restored, and the head it replaced.

## Where the code runs

There is one Rust implementation, in `aura-exec-tools/src/git_tool/checkpoint/`. It sits next to the other git mutations, as `docs/invariants.md` §1 requires. Its modules are `mod.rs` (types and ref naming), `snapshot.rs`, `scan.rs`, `remote.rs`, `restore.rs` and `read.rs` (ahead count and dirty files, no network). The executor gains `write-tree`, `commit-tree`, `read-tree`, `ls-files`, `cat-file` and `for-each-ref`, and a variant that takes environment variables (`GIT_INDEX_FILE`, author and committer).

- **Local members.** The app calls the library on the member's worktree.
- **Cloud members.** `CloudHub::checkpoint_work` and `CloudHub::restore_work` (new `hub/checkpoint.rs`) exec `/usr/local/bin/aura node checkpoint|restore --member <hex>` in `/workspace` over boxd exec. That needs no node and works on a stuck one. The new `aura node` subcommands (`aura-cli` `cli/cloud.rs`, `cloud_commands.rs`) print one `aura-checkpoint: {json}` line. A machine whose build lacks the subcommand counts as unconfirmed, which is safe: it blocks.
- **Never the user's checkout.** Only channel members' worktrees and their cloud machines are ever checkpointed. Both the app and the hub check this.

## The service in the app

The new `aura-app/src/event_loop/checkpoints/` holds:

- **`config.rs`** reads the optional committed `.aura/checkpoints.toml` from the project folder: `interval_minutes` 10, `at_risk_minutes` 30, `max_checkpoint_mb` 100, `keep_days` 7, `failures_before_at_risk` 3. A missing or bad file falls back to the defaults, and a bad one is logged.
- **`book.rs`** keeps `CheckpointBook`, held in `Coordinated` (`subagents/mod.rs` is at its line limit). For each member it records the last read (ahead, dirty, head and tree fingerprint, time), the last confirmed checkpoint (sha, time, fingerprint), consecutive failures and the last error, and the flagged and skipped paths. `at_risk(now, cfg)` takes the clock. A member is at risk when it has changes past its last confirmed fingerprint and that checkpoint, or the first sight of the changes, is older than `at_risk_minutes`, or when its failures reach the limit. The book also gives a JSON view and a short line.
- **`service.rs`** is a task started next to the merge queue service. It hears triggers (commit, turn end, timer, transition, asked), runs at most 4 checkpoints at once, one at a time per member, and merges triggers that arrive while one runs. It sends local members to the library and cloud members to the cloud hub. A tick every 60 s checkpoints working members whose interval has passed, and every member once per app run. It never wakes a sleeping machine. It writes audit lines (`member = <hex>`, so `member_log source=app` finds them) for each checkpoint, failure, restore, block and `accept_loss`. It posts a channel note naming the coordinator once for each newly flagged secret.
- **`observe.rs`** watches tool results the same way `factory/observe.rs` does. A successful `git_commit`, `git_commit_push` or `git_ship` triggers a checkpoint. It is hooked where `factory::observe::record` is called.
- **`guard.rs`** has `Transition` (Move, Placement, Replace, Destroy, Recall, IdleSleep, WorktreeCleanup, Archive) and `guard(member, transition, accept_loss) -> Result<Saved, Blocked>`. It always runs off the event loop. It passes when there is nothing to save, or when a checkpoint is confirmed. With `accept_loss` it passes and logs. Otherwise it blocks, listing the unsaved commits and files and why the save failed.
- **`restore.rs`** has the restore hooks and keeps the one-shot note for the member's next turn.

## Phase 1 (R1 to R4): wiring the transitions

**Triggers.** `lifecycle.rs` `handle_work_done` and `cloud/ended.rs` `handle_ended` trigger at turn end. The observer triggers after commits. The timer covers the rest.

**Guards** (R2):

- `cloud/replace.rs` `approve` (coordinator and user replace) checkpoints first. Only when that fails does it fall back to today's `unsaved_work` plus `loss_gate`, whose refusal now names the failed checkpoint.
- `move_anyway.rs` `run` (already confirmed by a second ask) tries a checkpoint before `destroy_reported` and says on the console whether it was saved.
- `placement.rs`: `recall` checkpoints before `hub.recall`. `move_to_cloud` guards the local worktree, and a failed save is refused once with a new `Confirm::MoveUnsaved`, so a second `/cloud` within 10 minutes is the user's `accept_loss`.
- The engine's `sleep_idle_machines` checkpoints channel members' machines (a set the app gives the hub) before hibernating, best effort, and keeps the reports for the app to collect.
- **Archive paths:**
  - `manage_members` gains `accept_loss` and runs the guard in the tool's own task before asking the loop.
  - The user's `/archive` runs the guard on a task and archives through the members desk when it passes. A block shows the unsaved work and waits for a second `/archive` (`Confirm::Archive`).
  - `archive_finished` is R4.3: Aura checks for itself that the branch is on origin and the tree is clean, or that a confirmed checkpoint covers it. When neither holds, the member stays, a checkpoint runs, and the coordinator is told what wasn't on origin.
- `worktrees::release` keeps a worktree whose state no confirmed checkpoint covers.

`/local` recall copies the work home and is guarded as above. `stop` destroys nothing: the turn end checkpoints. The orphan sweep only destroys machines of archived members, which the archive guard already covered. Aura has no re-clone path today, and any new workspace restores (R3).

**Restore** (R3):

- **Cloud.** At the end of `place_reported` (every start kind, the replace included), while the move mark still queues work, `restore_work` runs. It runs after every placement script, so no reset can come after it.
- **Local.** A member worktree checks for a restore before its first turn in each app run. `delivery::submit` holds a `MoveMark` while the restore runs on a task.
- **The note.** It names the checkpoint sha and time, and what differs from origin's branch (R3.3). Local turns get it through `turn_preamble` (`channels::join_preamble`). Cloud turns get it at the front of the prompt in `cloud/submit.rs` `run_prompt`.

**Visibility** (R4):

- `peer_row` gains `work: {ahead, dirty, last_checkpoint_at, at_risk}`, which `get_agent_state` and `list_agents` show.
- `member_stages` and `tasks::MemberStage` (`channel_tasks`) gain the same fields.
- `member_line` in `members_now` adds `, work at risk: …`.
- `AgentSummary` gains `work_at_risk: Option<String>`, filled in `subagents/status.rs`. `channel_side.rs` shows it in the warning colour, as it does `low_disk`.

**Docs.** `docs/unshipped-work.md` holds the requirements, design, decisions and test mapping. A link goes in `docs/README.md`, with a short section in `docs/software-factory.md`. `invariants.md` §1 and the `workspace.rs` invariant gain the `refs/aura/wip` exception. The changelog fragment goes in `repos/aura-harness/changelog.d/`.

## Phase 2 (R5 to R8)

- **R5.1.** `worktrees::release` and `release_archived` keep archived members' worktrees until `archived_at + keep_days`, and strays as well. A machine destroyed under `accept_loss` (when no checkpoint was confirmed) is hibernated and kept until its expiry instead, left out of the orphan sweep. If boxd can't keep a machine apart from the fleet's map cleanly, this part is reported as left over, since a confirmed checkpoint already holds everything else.
- **R5.2.** A `recover_work(member, pick?, into?)` coordinator tool lists the member's checkpoints (the second-parent chain) and its kept worktrees. Restoring one pushes it as the latest checkpoint of the target member (from a kept worktree, by checkpointing that worktree) and marks the target to restore before its next turn. No branch, PR or queue entry is involved.
- **R6.** `checkpoint_now(member)` returns once the checkpoint is confirmed. `unsaved_work()` lists the channel's members with unsaved work. The member tool `git_checkpoint` (`aura-exec-tools`) runs for the caller's own member id only. It is added to the tool defaults and to the hub's held-back `COMMIT_TOOLS`, and it is not in `GIT_REMOTE_TOOL_NAMES`, so the queue never takes it for a push.
- **R7.1.** A landed queue entry (`coordinator_view/notify.rs`) deletes `refs/aura/wip/*/<branch>` from the project folder. A daily sweep deletes the refs of members archived longer than `keep_days`.
- **R7.2 and R7.3.** These get tests. For R7.3, GitHub runs no Actions for non-branch refs and doesn't list them as branches; the doc says so for other forges.
- **R8.** A test checks that every audit line can be read through `member_log source=app`.

## Decisions (changeable)

- **Secret scan.** Aura's shipping runs no secret scan of its own. GitHub push protection is the only one, and it applies to these pushes too. So the checkpoint scanner uses strong token patterns only: flagged files are stored and reported, and a push-protection rejection drops just the flagged untracked files.
- **Configuration.** Settings are per project in the committed `.aura/checkpoints.toml`, with the defaults from the requirements.
- **Restore never overwrites.** A dirty workspace refuses the restore, and diverged local commits go to `refs/aura/displaced/*` first.
- **Idle sleep.** It keeps the disk, so its checkpoint is best effort and never blocks the sleep.
- **No persisted book.** The book isn't saved across app restarts: every member is checkpointed once at startup, which refills it.
- **Old builds block.** A cloud build without `aura node checkpoint` counts as unconfirmed, so its transitions need `accept_loss` until it updates.
- **Refs left behind.** A member's wip refs on a remote that rejects them aren't cleaned up locally, which leaves nothing to clean.

## Tests and acceptance

| Test | Where | How |
|---|---|---|
| 1 Session move | `checkpoint/tests/restore.rs` with a bare remote, plus a note test in `checkpoints/tests` | Automated: 3 commits and 2 modified files, then a fresh clone reset to main, restored with the same tip and files |
| 2 Failed push blocks | Core test with a bad remote; guard, replace (fake `on_exec`) and archive tests | Automated: refused with the unsaved work listed, passes with `accept_loss` |
| 3 Crash | Book and timer with a fixed clock; restore takes the newest of several checkpoints | Automated in parts; a real VM kill is by hand only |
| 4 Ignored and secret | `snapshot.rs` and `scan.rs` tests | Automated |
| 5 Visibility | `members_now` with a fixed clock 31 min after the last checkpoint | Automated |
| 6 Cleanup | Phase 2 landed hook against a bare remote | Automated |
| 7 Recovery | Phase 2 `recover_work` on a kept worktree | Automated |

The checks for each piece are `cargo test -p aura-exec-tools`, `-p aura-engine-cloud`, `-p aura-cli` and `-p aura-app` (focused modules), then `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `bash scripts/check_file_size.sh` before each ship. Files stay under 500 lines and functions under 50.

## What could go wrong

- **Conflicts with RUS563's VM boot work.** It touches the same area, so restore hooks into the app's `place_reported`, not `hub/seed.rs`. Pull main before each ship.
- **Old builds.** A machine on an old build can't checkpoint until it updates, and its transitions then need `accept_loss`. This is said in the report.
- **What only the user can provide.** The GitHub App (or the user's own credentials, for local members) needs contents write, which it already has for shipping. Other forges may need their CI told to ignore `refs/aura/*`.
