---
name: Local git agent keeps the user's checkout in sync
overview: Add a git agent that runs on the hub for each repo whose channel coordinator runs on this computer. It keeps local main fast-forwarded to origin after landings, checks out a member's branch for review when the coordinator asks, and reports in sync, behind or blocked. It never discards, overwrites or force-pushes anything.
created_at: 2026-12-02T05:31:28Z
author: af76b26efcd20f250a692b8e1e809de03dec377925fc0381771696020769b40b
model: claude/claude-opus-5-5
machine: aura-rus220-af76
todos:
- id: coord-219
  content: Check RUS219's assign placement work; merge main/its branch when available
  status: pending
- id: git-runner
  content: Add local_git/git.rs runner with closed allowlist and argument guard
  status: pending
- id: observe-sync
  content: Add observe.rs, sync.rs (pure decide + apply) and state.rs
  status: pending
- id: review
  content: Add review.rs branch validation and safe review checkout
  status: pending
- id: git-tests
  content: 'Write temp-repo tests: in-sync, behind, dirty overlap/non-overlap, ahead, review cases, guard'
  status: pending
- id: desk-worker
  content: Add event_loop/local_git desk, worker and supervisor with restart
  status: pending
- id: wiring
  content: Wire start/refresh into run_event_loop and Sweep, runs_here, landing wake
  status: pending
- id: reports-line
  content: Post channel notes on transitions and add the members_now line
  status: pending
- id: tool
  content: Add local_git tool, register it, COORDINATOR_TOOLS, mode_gate, coordinator rules
  status: pending
- id: service-tests
  content: Test local-only selection, supervisor start/restart and tool scoping
  status: pending
- id: docs
  content: Update invariants.md, check_invariants.sh, docs/local-git.md, configuration.md, changelog
  status: pending
- id: verify-ship
  content: Run fmt, clippy, tests, size and invariant checks; git_ship
  status: pending
---

# Local git agent keeps the user's checkout in sync

Add a git agent that runs on the hub for each repo whose channel coordinator runs on this computer. It keeps local main fast-forwarded to origin after landings, checks out a member's branch for review when the coordinator asks, and reports in sync, behind or blocked. It never discards, overwrites or force-pushes anything.

## Todos

- [ ] Check RUS219's assign placement work; merge main/its branch when available
- [ ] Add local_git/git.rs runner with closed allowlist and argument guard
- [ ] Add observe.rs, sync.rs (pure decide + apply) and state.rs
- [ ] Add review.rs branch validation and safe review checkout
- [ ] Write temp-repo tests: in-sync, behind, dirty overlap/non-overlap, ahead, review cases, guard
- [ ] Add event_loop/local_git desk, worker and supervisor with restart
- [ ] Wire start/refresh into run_event_loop and Sweep, runs_here, landing wake
- [ ] Post channel notes on transitions and add the members_now line
- [ ] Add local_git tool, register it, COORDINATOR_TOOLS, mode_gate, coordinator rules
- [ ] Test local-only selection, supervisor start/restart and tool scoping
- [ ] Update invariants.md, check_invariants.sh, docs/local-git.md, configuration.md, changelog
- [ ] Run fmt, clippy, tests, size and invariant checks; git_ship

<!-- end of generated header: edit below -->

## How it works today

A channel's coordinator runs in the hub's event loop (`run_event_loop`, on the user's machine) unless the user moved it to a cloud machine. `CloudState::machine_of` and the saved placements tell which. Members can be local, each in its own worktree on an `aura/*` branch (`isolation/member.rs`), or on cloud machines (`ChannelPlacement::Cloud`, `cloud_starts`). Their ships go through the merge queue (`factory/service.rs`), and with a remote set the queue lands by pushing to origin's target (`integrate/land.rs`). So origin's main moves while the user's local `main` and their project checkout stay where they were. Nothing on the hub fetches or fast-forwards the user's checkout. Cloud members can't reach the hub or the checkout, so the fix has to run on the hub.

I checked with RUS219 about its `assign` placement option: nothing is pushed or on main yet. This design does not depend on it. The git agent is tied to where the **coordinator** runs, not to the channel's default placement, so mixed placements from RUS219's change are covered without touching `add_agent` or the `assign` schema. While building I merge main often and merge RUS219's branch once it lands. The only shared spots are `COORDINATOR_RULES` in `channels/prompt.rs` and `COORDINATOR_TOOLS`.

## Design choice: deterministic worker, not a model

The "local git agent" will be a background worker in the hub that has a fixed set of git operations, not an LLM member. A model could be talked into a reset or a force push. A worker with a closed allowlist cannot, it costs no tokens, it never shows up in archiving, and every case can be tested exactly. The coordinator talks to it through a new `local_git` tool. The user sees what it does through notes posted in the channel and asks for checkouts through the coordinator. A member row and a slash command would need `crates/ui` changes, which is RUS218's area, so they stay as a follow-up.

## Safety rules (enforced in code)

- Local main moves only by fast-forward. If main is checked out, the worker runs `merge --ff-only` in that worktree. If not, it runs `git fetch origin refs/heads/<target>:refs/heads/<target>`. That fetch has no `+`, so git itself refuses a non-fast-forward and refuses a branch checked out in any worktree, all in one atomic step.
- A tracked change in the checkout that the update would touch blocks the sync. The worker compares `diff --name-only local..origin` with the dirty files and reports which ones clash. Edits to other files carry over, and git's own two-way merge check backs this up. A merge, rebase, cherry-pick or revert in progress also blocks.
- If local main has commits that are not on origin (ahead or diverged), the worker leaves it alone and reports it.
- A review checkout refuses any tracked dirt. It never moves a local branch that has commits not on origin. If the branch is checked out in a member's worktree, it reports that path instead.
- The git runner allows only these subcommands: `fetch`, `rev-parse`, `rev-list`, `merge-base`, `status`, `diff`, `merge`, `switch`, `worktree`, `remote`. It also rejects these arguments: `--force`, `-f`, `-C`, `--discard-changes`, `--hard`, a `merge` without `--ff-only`, any `worktree` subcommand but `list`, any `remote` subcommand but `get-url`, and any `+` refspec whose destination is outside `refs/remotes/`. There is no `push`, `reset`, `clean`, `stash` or `branch -D`. Every command runs with a timeout and `GIT_TERMINAL_PROMPT=0`.

## Parts and files

The git side lives in a new module, `crates/surface/aura-app/src/local_git/`, registered as `pub mod local_git;` in `lib.rs`:
- `mod.rs` holds the module docs: invariants, assumptions and failure modes.
- `git.rs` is the runner and argument guard. It is a declared §1 exception.
- `observe.rs` reads the repo state into an `Observation`: target tips, ahead/behind counts, where the target is checked out (pure parsing of `worktree list --porcelain`), dirty files (pure parsing of `status --porcelain`) and any operation in progress.
- `sync.rs` has a pure `decide(&Observation, incoming) -> Decision`, with outcomes InSync, FastForwardCheckout, FastForwardRef and Blocked(reason), plus the async `sync` that runs it.
- `review.rs` has `valid_branch` and `check_out(repo, branch)`. Checking out the target branch takes the user back to main and syncs.
- `state.rs` defines `SyncState`, a kind (in_sync, behind, blocked, unavailable) plus tips, counts, reason, review branch and checked time, with `line()` and `to_json()`.
- `tests/` holds tests against real temp repos (an origin, a clone, and a member worktree).

The hub side lives in a new module, `crates/surface/aura-app/src/event_loop/local_git/`:
- `mod.rs` defines `LocalGitDesk`, added as a field of `coordinator_view::Coordinated`, so `AgentHub` construction is unchanged. It holds the wanted channels, the per-repo workers, and `status_line(coordinator)`, `request(coordinator, Request)` and `wake(common)`. It also has the pure `local_channels(summaries, runs_here)`.
- `supervisor.rs` groups the local channels by repo, using `RepoPaths::common` and requiring an `origin` remote. It starts one worker per repo, restarts a worker or the supervisor itself when its `JoinHandle` has finished (it died or panicked), and stops workers whose repo has no local channel left.
- `worker.rs` runs one repo's loop. It wakes on a landing, on a request, or every 5 minutes, leaves at least 15 seconds between fetches, and caps each cycle at 5 minutes. Requests go through an mpsc channel so all git work on a repo is serialized, with one writer per repo.
- `reports.rs` posts `Local git: ...` notes in the repo's local channels through `post_note`, which wakes no model. It posts when main fast-forwards, when a new block reason appears, when the block clears, and when a review checkout happens. It does not repeat a reason it already posted.
- `tool.rs` defines `LocalGitTool` (`local_git`) with `{action: status|sync|checkout, branch?}`. It is scoped to the caller's own channel, as `queue_status` is. Where no worker runs, it says why: the coordinator is on a cloud machine, the repo has no origin, or the agent is turned off.
- `tests.rs` covers local-only selection, tool scoping, and supervisor start and restart.

The wiring touches these files:
- In `event_loop/mod.rs`, `run_event_loop` calls `local_git::start(hub, commands, quit)` next to `factory::service::start` and then does a first refresh.
- In `event_loop/run.rs`, `Arrived::Sweep` (every 60 seconds) also calls `local_git::refresh(state)`. That reads `channel_summaries`, keeps the channels whose coordinator runs here, and passes them to the desk.
- `event_loop/cloud/offline.rs` gets `CloudState::runs_here(agent)`: the agent is not moving and has no machine, and while the hub is down it is not in the saved placements either. It goes there because `cloud/mod.rs` is at 498 lines.
- In `factory/service/coordinators.rs`, `tell_coordinators` calls `hub.coordinated.local_git.wake(&common)` when the queue moved, so a landing triggers a sync with no coordinator involved.
- In `channels/prompt.rs`, `members_now` adds a `- local git: ...` line for a coordinator with a worker. The block is already stripped on the next turn. `COORDINATOR_RULES` gets one bullet saying when to use it.
- In `harness/kernel.rs`, `LocalGitTool` is registered. `coordinator_view_tool_definitions()` gets its definition.
- In `aura-engine-registry/src/definitions/coordinator_tools.rs`, `LOCAL_GIT_TOOL_NAME` is added and put in `COORDINATOR_TOOLS`. In `aura-agent-kernel/src/policy/check/mode_gate.rs`, `local_git` is classed as WorkspaceMutation.
- In `scripts/check_invariants.sh`, the §1 git band allows `crates/surface/aura-app/src/local_git/git.rs`, and `docs/invariants.md` gets a subprocess-table row for it.
- I add a new `docs/local-git.md`, document `AURA_LOCAL_GIT=off` in `docs/configuration.md`, and write a changelog fragment in `repos/aura-harness/changelog.d/`.

## Coordinator instructions

The new bullet will say: when you run on this computer, a local git agent keeps the user's checkout in step. Local main follows each landing on its own, and the `local git` line in `<members_now>` says whether it is in sync, behind or blocked, and why. When it is blocked, tell the user; it never touches their work. When the user wants to review a member's work locally, call `local_git` with `checkout` and the member's branch (from `queue_status` or the member's report), and `checkout` with `main` to go back. Call `sync` only when the user asks.

## Tests

The git-backed tests (tempfile repos) cover these cases:
- In sync: no change and no note.
- Behind with main checked out: main fast-forwards.
- Behind with main not checked out: the ref fast-forwards, and a later checkout of it is refused cleanly.
- Dirty files that overlap the update: blocked, and both the files and main are unchanged.
- Dirty files elsewhere: synced, and the edits are kept.
- A merge in progress: blocked.
- Local ahead or diverged: blocked and untouched.
- Review of a new branch: it is checked out.
- Review with a dirty tree: refused.
- Review of a local branch with extra commits: refused.
- Review of a branch checked out in a member worktree: the path is reported.
- The guard rejects forcing arguments.

Pure tests cover `decide`, the porcelain parsers, `valid_branch`, `local_channels`, which leaves out cloud or moving coordinators and channels with no project, and the state line. Service tests check that a worker starts only for a local coordinator's repo with an origin, is restarted after it is aborted, and stops when the channel goes. The tool tests check that only a coordinator can call it, and only for its own channel.

Before shipping I run, from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-app local_git`, the touched crates' tests, `bash scripts/check_file_size.sh` and `bash scripts/check_invariants.sh`.

## What the user has to do

They rebuild and restart the local hub. The project needs an `origin` remote that `git fetch` can reach with the user's own git credentials. Setting `AURA_LOCAL_GIT=off` turns the agent off.

## What could go wrong

- Fetches can race with other fetches of origin, such as the cloud snapshot fetch. A `cannot lock ref` failure is retried once and then counts as a passing fetch failure. Only three failures in a row show as unavailable.
- If two channels on one repo use different worktrees as their project folders, the first channel's checkout is used for reviews. That is noted in the docs.
- If origin's main was rewritten, the fetch without `+` fails. That is reported as blocked and never followed.
