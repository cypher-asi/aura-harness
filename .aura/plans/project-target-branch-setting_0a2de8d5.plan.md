---
name: Project target branch setting
overview: Give every project a target branch the user can see and change in Project info and the project's context menu. When it is unset, detect the remote's default branch and fall back to `main` only last. Route the merge queue, the local git agent, member branches, cloud machines and the runner through that one resolution, and have a waiting queue follow a changed target without a restart.
created_at: 2026-12-05T22:35:28Z
author: 7262f6204147a149de723b0087104bb52369913302e00056b457ec7b9226e546
model: claude/claude-opus-5-5
machine: aura-rus501-7262
todos:
- id: start
  content: git_start_task for the target branch work
  status: pending
- id: mq-target
  content: 'aura-exec-merge-queue: target/ module (setting, detect, describe, blocking) with precedence doc and tests'
  status: pending
- id: mq-follow
  content: 'aura-exec-merge-queue: TargetFollower, refresh_target, follow_target, drop_target_holds, with_feed, runner start; retarget integration tests'
  status: pending
- id: ui-types
  content: 'aura-ui: ProjectTargetView/Edit, ProjectSummary.target, UiEvent::SetProjectTarget (event.rs stays at 500 lines)'
  status: pending
- id: app-wiring
  content: 'aura-app: follower in open.rs, RepoQueue.target(), supervisor learn+resolve, member start point, project_target cache and handler, prompt texts; tests'
  status: pending
- id: cloud
  content: 'aura-engine-cloud: seed scripts and runner clone write aura.target, set_runner_target; tests'
  status: pending
- id: tui
  content: 'aura-ui-terminal: Project info target section, Target branch menu item and input prompt; tests'
  status: pending
- id: docs
  content: docs/target-branch.md, links from local-git.md and merge-queue-runner.md, changelog.d entry
  status: pending
- id: checks
  content: fmt, clippy -D warnings, affected crates' tests, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report where the setting is
  status: pending
---

# Project target branch setting

Give every project a target branch the user can see and change in Project info and the project's context menu. When it is unset, detect the remote's default branch and fall back to `main` only last. Route the merge queue, the local git agent, member branches, cloud machines and the runner through that one resolution, and have a waiting queue follow a changed target without a restart.

## Todos

- [ ] git_start_task for the target branch work
- [ ] aura-exec-merge-queue: target/ module (setting, detect, describe, blocking) with precedence doc and tests
- [ ] aura-exec-merge-queue: TargetFollower, refresh_target, follow_target, drop_target_holds, with_feed, runner start; retarget integration tests
- [ ] aura-ui: ProjectTargetView/Edit, ProjectSummary.target, UiEvent::SetProjectTarget (event.rs stays at 500 lines)
- [ ] aura-app: follower in open.rs, RepoQueue.target(), supervisor learn+resolve, member start point, project_target cache and handler, prompt texts; tests
- [ ] aura-engine-cloud: seed scripts and runner clone write aura.target, set_runner_target; tests
- [ ] aura-ui-terminal: Project info target section, Target branch menu item and input prompt; tests
- [ ] docs/target-branch.md, links from local-git.md and merge-queue-runner.md, changelog.d entry
- [ ] fmt, clippy -D warnings, affected crates' tests, check_file_size.sh
- [ ] git_ship and report where the setting is

<!-- end of generated header: edit below -->

## How it works today

Everything that needs the queue's target calls `aura_exec_merge_queue::resolve_target(dir)` in `crates/exec/aura-exec-merge-queue/src/target.rs`. It reads `.aura/merge-queue.toml` as committed on `refs/heads/main` or `refs/remotes/origin/main`, and otherwise returns `DEFAULT_TARGET = "main"`. The callers are the hub's queue (`aura-app/src/event_loop/factory/service/open.rs`), the cloud runner (`runner/start.rs`, `scan.rs`, `intake.rs`), `git_ship`, `git_start_task`, the push guard (`aura-exec-tools/src/git_tool`), the local git supervisor (`event_loop/local_git/supervisor.rs`) and cloud seeding (`aura-engine-cloud/src/hub/seed.rs`, `snapshots/source.rs`). Member worktrees (`aura-app/src/isolation/member.rs`, `queue_target`) read the working tree's file and fall back to `main` on their own.

A repo with only `master` therefore resolves to `main` everywhere. Three things go wrong:

- The local worker fetches a branch that doesn't exist.
- The queue's `GitIntegrator` is built once with `QueueConfig::unchecked("main")`, so it holds with "origin has no branch main". That hold (`HoldKind::Runner`, no target tip) only retries every 10 minutes, still against `main`.
- The target is fixed when the queue opens (`RepoQueue.target`, `GitIntegrator.config`). Nothing short of a restart could change it, even if resolution were fixed.

Projects live in the registry (`aura_engine_registry::Project`, persisted as `ProjectRecord`) with only an id, a folder and flags. No UI edits project settings. The terminal UI, which the desktop app draws as well, has a read-only Project info dialog (`renderer/modals/project_info.rs`) and a project context menu (`context_menu/open.rs`).

## Decisions

- **The setting is stored in the repo's own git config as `aura.target`**, written with `git config --local`. The queue is per repo, and every reader already has only a repo path: the queue, the runner, git tools in any worktree, member isolation and cloud seeding. The shared config of the common git dir is seen by every worktree, survives restarts and needs no registry migration. Two projects in the same repo share it, as they share the queue. The app shows and edits it as the project's "Target branch". `git config aura.target master` from a shell does the same thing.
- **Precedence, written in the `target` module doc:**
  1. The project setting.
  2. The `.aura/merge-queue.toml` committed on the repo's default branch (the local branch, else `origin/<default>`).
  3. The remote's default branch: `refs/remotes/origin/HEAD`, else the only one of `main` and `master` that exists on origin or locally.
  4. `main`.

  The setting wins because it can be set before anything lands, which breaks the deadlock of a config that is itself waiting in the queue. A repo with no readable default branch still falls back to the working tree's file, as today.
- **The forge's default branch** is learned with `git remote set-head origin --auto`, which asks the remote for its HEAD. It runs only when `origin/HEAD` is missing, at most once every 10 minutes per repo, with a timeout. The queue's opening, the local git supervisor and the project target refresh call it. `resolve_target` itself never touches the network.
- **The queue follows the target.** A new `TargetFollower` integrator wraps a `GitIntegrator` built by a closure. It re-resolves on every processor turn and rebuilds the inner integrator when the target changed, keeping the queue's feed (`GitIntegrator::with_feed`).

  When the target changes, the queue drops its automatic holds: the hold, the broken target and the parked entries, all of which were about the old target. A user's manual pause stays. It then announces the change and wakes. This happens on its own within one poll (15 s), even after a `git config` edit from a shell. The app also triggers it at once when the setting is edited.
- **Cloud machines** get the hub's resolved target written into their workspace's `aura.target` by the seed scripts (`start_branch`, `fork_branch`), so `git_ship` there agrees with the hub. The runner's clone gets it in `clone_script`. When the setting changes, the app pushes it to a running runner's clone with one exec (best effort, logged); the runner's own follower then picks it up. Machines seeded earlier keep their value until they are placed again; the doc says so.
- **UI, kept small.** `ProjectSummary` gains `target: Option<ProjectTargetView>`, filled from a per-folder cache in `aura-app`, so no new `UiCommand` is needed. There is one new `UiEvent::SetProjectTarget(ProjectTargetEdit)`. `event.rs` sits at 499 lines, so one blank line between two variants is dropped to stay at 500.

  The edit prompt reuses the Integrations input line: a new `Asking::ProjectTarget` variant in `app/apps/integrations.rs`, with no new `AppState`.

## Phase 1: Resolution and the following queue (aura-exec-merge-queue)

- Turn `src/target.rs` into a `src/target/` module:
  - `mod.rs`: `resolve_target` keeps its signature. New `describe_target(dir) -> ResolvedTarget { branch, source: TargetSource, setting }` with sources Setting, RepoConfig, RemoteDefault and Fallback. New `resolve_target_blocking(dir)`, which runs the async resolution on a current-thread runtime in a scoped thread, so it is safe from sync code inside or outside a runtime.
  - `setting.rs`: `SETTING_KEY = "aura.target"`, plus `read_setting` and `set_target_setting(dir, Option<&str>)`. Setting validates with `git check-ref-format --branch`; `None` unsets.
  - `detect.rs`: `remote_default(dir)` (local reads only), and `learn_remote_default(dir)` with the 10-minute memo.
- Read the committed config from the detected default branch instead of the hard-coded `CONFIG_REFS`.
- `src/follow.rs`: `TargetFollower`. It is built from the repo top and a `Fn(&str) -> GitIntegrator` closure, and exposes `target()` (sync, current). It implements every `Integrator` method by delegating, plus the new trait method `refresh_target() -> Option<String>`, which defaults to `None`.
- `processor/retarget.rs`: `MergeQueue::follow_target()` calls `refresh_target`. On a change it calls `QueueState::drop_target_holds` (new, in `state/retarget.rs`), announces `Changed` and wakes. `supervise.rs` `next_step` calls it before `release_hold`.
- Add `GitIntegrator::with_feed`. Change the runner's `start.rs` to build its integrator through a `TargetFollower`.
- Remove nothing public: `DEFAULT_TARGET` stays as the last fallback. Export the new items from `lib.rs`.

## Phase 2: The app follows it (aura-app, aura-exec-tools, aura-node)

- In `factory/service/open.rs`, build the integrator closure (forge, credit, runner lease) and wrap it in `TargetFollower`. `RepoQueue.target: String` becomes a follower handle with `fn target()`. Every long-lived copy reads it per use instead of capturing it: `service.rs`, `coordinators.rs`, `journal.rs`, `reports.rs`, `scan.rs` and `runner.rs` (`PollJob.target`). Call `learn_remote_default` before opening.
- `local_git/supervisor.rs` `resolve` calls `learn_remote_default` before `resolve_target`. A changed target already restarts the worker on the next refresh.
- `isolation/member.rs` `queue_target` uses `resolve_target_blocking`, so new member branches start at `origin/master`.
- New `event_loop/project_target.rs`:
  - A cache of `ProjectTargetView` per project folder, read by `record_loader/lists.rs` `project_summary`.
  - `refresh(state)`: at startup, on the minute sweep next to `local_git::refresh`, and after an edit. It resends the lists only when a view changed.
  - `handle_set(state, edit)`: writes the setting, calls the repo queue's `follow_target`, pushes the target to a running runner, runs `local_git::refresh`, refreshes the cache and shows a short notice or the git error.
  - It is routed in `ui_events/mod.rs` `domain_of` (Roster) and `roster.rs`.
- Replace "main unless the repo's committed .aura/merge-queue.toml names another" in `factory/mod.rs`, `aura-node/.../chat/turn.rs` and `aura-exec-tools/src/git_tool/tools_ship.rs` with wording about the project's target branch. Fix the `origin/main` hint at `git_tool/mod.rs:206`.

## Phase 3: Cloud seeding and runner (aura-engine-cloud)

- `workspace.rs` `start_branch` and `fork_branch` add `git config aura.target '<target>'` after the `cd`. The target is already validated by `branch()`.
- `hub/queue_runner.rs`: `clone_script` takes the target and writes it in the clone. A new `CloudHub::set_runner_target(machine, spec, target)` execs the same line on a live runner.
- Make the `PULL_BRANCH` doc and the module docs say "the resolved target".

## Phase 4: The setting in the UI (aura-ui, aura-ui-terminal, desktop through it)

- `aura-ui/src/events/views/agents.rs`:
  - `ProjectTargetView { branch, source: ProjectTargetSource, setting: Option<String>, note: Option<String> }`.
  - `ProjectTargetEdit { project_id, branch: Option<String> }`.
  - `ProjectSummary.target` with `#[serde(default)]`.
- `event.rs`: add `SetProjectTarget`.
- Terminal Project info dialog gets a section with these lines:
  - "MERGE TARGET".
  - "Branch: master".
  - "From:", one of "set for this project", ".aura/merge-queue.toml", "origin's default branch" or "default (main)".
  - Any note.
  - The hint "Right-click the project, Target branch… to change it".
- Context menu: `MenuItem::TargetBranch` ("Target branch…") on project menus (`open.rs`, `run.rs`). It asks on the input line: "Target branch of <project> (empty detects it): ", prefilled with the current setting. Enter sends the edit; empty sends `None`.

## Docs and changelog

- New `repos/aura-harness/docs/target-branch.md`. It covers where the setting is, the precedence, detection, how a waiting queue follows a change, cloud machines and the runner, and that projects in one repo share the setting.
- One-line links from `docs/local-git.md` and `docs/merge-queue-runner.md` §9.
- A changelog entry at `repos/aura-harness/changelog.d/<branch's last segment>.md`, named after the branch `git_start_task` returns.

## Tests (each fails on the old code)

- In `aura-exec-merge-queue` `target/tests.rs`:
  - A master-only clone resolves `master` through `origin/HEAD`.
  - A master-only repo without `origin/HEAD` resolves `master` by probing.
  - `origin/HEAD` beats `main` when both exist.
  - The setting beats the committed config.
  - The config is read from `master`.
  - An invalid setting is refused, and unsetting it goes back to detection.
  - `learn_remote_default` sets `origin/HEAD`.
  - `describe_target` reports its source.
  - The blocking variant works inside a tokio test.
- `tests/it/retarget.rs`:
  - A master-only world lands an entry on `master` through `TargetFollower`.
  - A queue held on a missing `main` (config committed on master naming `main`) lands on `master` after `set_target_setting` and `follow_target`.
  - A manual pause survives the change.
  - `world_on(branch)` is added to the support module.
- State unit test for `drop_target_holds`.
- aura-app:
  - `local_git` `resolve` gives target `master` for a master-only origin.
  - A new member worktree starts at `origin/master`.
  - `project_target` set and refresh against a temp repo.
- aura-engine-cloud: the seed and clone scripts carry `git config aura.target`.
- Terminal UI:
  - The menu item asks and sends `SetProjectTarget` with `Some` or `None`.
  - Project info draws the target lines.

## Checks before shipping

Run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-exec-merge-queue -p aura-app -p aura-engine-cloud -p aura-exec-tools -p aura-ui -p aura-ui-terminal`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
