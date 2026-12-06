---
name: Channel target branch setting
overview: 'Move the target branch setting from the project to the channel: a "Target branch" field in the channel form (create and edit, which the desktop app and terminal UI share), stored on the channel record and applied to the channel''s repo so the queue, local git, member branches and cloud machines all follow it. Remove the project UI added before.'
created_at: 2026-12-05T23:09:21Z
author: 7262f6204147a149de723b0087104bb52369913302e00056b457ec7b9226e546
model: claude/claude-opus-5-5
machine: aura-rus501-7262
todos:
- id: start
  content: git_start_task from the previous branch
  status: pending
- id: store
  content: 'aura-store-db: target_branch on ChannelRecord/NewChannel/ChannelUpdate, update applies it, test'
  status: pending
- id: ui-types
  content: 'aura-ui: target_branch on CreateChannel/UpdateChannel, ChannelSummary.target, TargetBranchView; remove project target types'
  status: pending
- id: app
  content: 'aura-app: channel_target module (apply latest-wins, views, refresh), handlers, remove project_target; tests'
  status: pending
- id: tui
  content: 'Terminal UI: Target branch field in the channel form; remove project menu item and Project info section; tests'
  status: pending
- id: docs
  content: docs/target-branch.md, module docs, changelog fragment
  status: pending
- id: checks
  content: fmt, clippy -D warnings, affected crates' tests, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report where the field is
  status: pending
---

# Channel target branch setting

Move the target branch setting from the project to the channel: a "Target branch" field in the channel form (create and edit, which the desktop app and terminal UI share), stored on the channel record and applied to the channel's repo so the queue, local git, member branches and cloud machines all follow it. Remove the project UI added before.

## Todos

- [ ] git_start_task from the previous branch
- [ ] aura-store-db: target_branch on ChannelRecord/NewChannel/ChannelUpdate, update applies it, test
- [ ] aura-ui: target_branch on CreateChannel/UpdateChannel, ChannelSummary.target, TargetBranchView; remove project target types
- [ ] aura-app: channel_target module (apply latest-wins, views, refresh), handlers, remove project_target; tests
- [ ] Terminal UI: Target branch field in the channel form; remove project menu item and Project info section; tests
- [ ] docs/target-branch.md, module docs, changelog fragment
- [ ] fmt, clippy -D warnings, affected crates' tests, check_file_size.sh
- [ ] git_ship and report where the field is

<!-- end of generated header: edit below -->

## Starting point

The previous task's branch (`aura/project-target-branch-setting-rus501`) is in the merge queue and not yet on main. This task starts from that branch so it builds on the resolution, follower and cloud work. Only the place the setting lives and is edited changes.

## Decisions

- **The field is on the channel.** `ChannelRecord`, `NewChannel` and `ChannelUpdate` (aura-store-db) get `target_branch: Option<String>`. Old rows read as `None`. The channel form (search row "+" for a new channel, channel menu "Edit channel…") gets a **Target branch** line after Project and before Agents run. Empty means detect. The desktop app draws the same form, so one change covers both.
- **How a channel's setting reaches the queue.** The queue and the local git worker are kept per repo (keyed by the common git dir), not per channel. The channel's setting is therefore applied to its project's repo as `aura.target` in the repo's git config. That is what the queue, `git_ship`, member worktrees, the local git agent and cloud seeding already read. Two channels on one repo share its queue. When their settings differ, the most recently updated channel's wins, and the other channel's form shows a note saying which branch its repo's queue lands on. Clearing a channel's setting writes another channel's setting on the same repo if one has it, else unsets `aura.target`, so the branch is detected again.
- **Precedence is unchanged.** The channel setting (as `aura.target`) wins over `.aura/merge-queue.toml`. Then come the remote's default branch, then `main`. The module doc of `aura_exec_merge_queue::target` and `event_loop/channel_target.rs` say so.
- **Without a restart.** Saving the form writes the setting, has the repo's queue follow at once (`follow_target`), pushes the branch to the cloud runner and refreshes the local git worker. The queue also re-reads every turn.
- **The project UI goes.** This removes the "Target branch…" project menu item, the MERGE TARGET section of Project info, `ProjectSummary.target`, `UiEvent::SetProjectTarget` and the `project_target` module.

## Changes

- `aura-store-db`: add the `target_branch` fields, and have update apply them. Add a round-trip test.
- `aura-ui`: add a `target_branch` field to `CreateChannel` and `UpdateChannel`, and `ChannelSummary.target: Option<TargetBranchView>`. Rename `ProjectTarget*` to `TargetBranch*` and remove `ProjectTargetEdit`. `event.rs` stays at 500 lines.
- `aura-app`: the `channel_target` module (replacing `project_target`) has `apply(hub, repo)` for the latest-wins sync, a views cache by channel id that the channel summaries carry, and refresh on startup and on the sweep. The create and update handlers apply the setting and follow the queue, and say what it lands on.
- Terminal UI: a `ChannelField::Target` line in the form, filled from the channel's setting when editing, with a hint showing the detected or effective branch. Sent with create and update.
- Tests: the store round-trip; the form sending the branch (and `None` when empty); the app applying a channel's setting to the repo, clearing it, latest-wins between two channels, and a held queue going on after an edit.
- Docs and changelog: rewrite `docs/target-branch.md` to describe the channel field, and add a changelog fragment for this branch.
