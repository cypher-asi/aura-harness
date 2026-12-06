---
name: 'Channel right panel: Members, Queue, Tasks, Info, History'
overview: Reorder the open channel's right-panel tabs to MEMBERS, QUEUE, TASKS, INFO, HISTORY, remember the last tab the user picked across channel switches, and add landed merges to HISTORY. The desktop app hosts the same App, so one change covers both front ends.
created_at: 2026-12-05T04:31:44Z
author: c9dded57919a716ab6efee3c513ca5ef43f9e96afe823ae63ef532708c783ccf
model: claude/claude-opus-5-5
machine: aura-rus451-c9dd
todos:
- id: start
  content: git_start_task, and tell RUS449/RUS447 the Members list and swarm tree stay untouched
  status: pending
- id: order
  content: Reorder IN_CHANNEL to Members, Queue, Tasks, Info, History and fix docs
  status: pending
- id: remember
  content: Remember the last picked channel tab in ChannelState and open channels on it
  status: pending
- id: history
  content: Add landed merges to HISTORY (history/merges.rs, Merge kind, render, click opens entry)
  status: pending
- id: tests
  content: Update order tests (terminal + desktop) and add switching, memory, per-section and merge tests
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file size check
  status: pending
- id: ship
  content: Add changelog fragment and git_ship
  status: pending
---

# Channel right panel: Members, Queue, Tasks, Info, History

Reorder the open channel's right-panel tabs to MEMBERS, QUEUE, TASKS, INFO, HISTORY, remember the last tab the user picked across channel switches, and add landed merges to HISTORY. The desktop app hosts the same App, so one change covers both front ends.

## Todos

- [ ] git_start_task, and tell RUS449/RUS447 the Members list and swarm tree stay untouched
- [ ] Reorder IN_CHANNEL to Members, Queue, Tasks, Info, History and fix docs
- [ ] Remember the last picked channel tab in ChannelState and open channels on it
- [ ] Add landed merges to HISTORY (history/merges.rs, Merge kind, render, click opens entry)
- [ ] Update order tests (terminal + desktop) and add switching, memory, per-section and merge tests
- [ ] fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file size check
- [ ] Add changelog fragment and git_ship

<!-- end of generated header: edit below -->

## What "right menu" means in the code

The right panel next to the chat is the side panel, `SidePanelTab` in `crates/ui/aura-ui-terminal/src/app/processes/side_tab.rs`. With a channel open its bar already lists five tabs, `IN_CHANNEL`: MEMBERS, INFO, QUEUE, TASKS, HISTORY. Outside a channel it shows the agent app's tabs (FILES, REPO, TRACE, TASKS, PROCESSES, HOST); that is a different context and stays as it is. The desktop app (`aura-desktop`) hosts the same terminal `App` and draws its bar from `pane_chrome()`, so it follows `IN_CHANNEL` with no desktop code change, only its tests.

So the request maps onto the existing channel panel. Three things are missing:

- The order. It must become MEMBERS, QUEUE, TASKS, INFO, HISTORY.
- Memory. `open_channel_by_id` in `app/apps/channels/mod.rs` always calls `show_side_tab(SidePanelTab::ChannelMembers)`, so the pick is lost on every channel open or switch.
- HISTORY lists only the user's messages (posts, typed messages, `/plan` requests). The brief asks for finished work there too.

## Design decisions

- **Reuse every existing view.** MEMBERS keeps the fold list in `channels/side.rs` (RUS447's Archived header work and RUS449's swarm tree are untouched). QUEUE, TASKS (the project's plans with their todos, as today) and INFO (description, coordinator, project, branch) stay as they are; only their place in the bar moves.
- **Members and the swarm tree.** RUS449's live tree is the SWARM chat tab, not the side panel. MEMBERS stays the compact list and the tree stays in SWARM; I tell RUS449 and RUS447 that I don't touch their files.
- **Remembering is in-session and global.** The app keeps one "last channel tab picked". Every channel opens on it, and it outlives leaving CHANNELS and coming back. Nothing in the UI saves panel layout to disk today (the open channel is remembered in memory the same way), so restarts still open on MEMBERS. Saving it to disk would need a new event and storage, so it is left as a follow-up.
- **HISTORY adds landed merges.** Merged entries of the channel's merge queue become history items, dated by `finished_at` (else `changed_at`, else `queued_at`), with a green `StatusDot::Ok` from the design system. The first row reads `Landed <branch>` and the muted second row reads `20:31 · merged into main · RUS3`. Clicking one opens the entry in full with `open_merge_entry`, the same view QUEUE opens.
- **Finished to-dos are not copied into HISTORY.** A `TodoView` has no time, so it cannot sit under a day heading. Finished to-dos stay in TASKS' plans and in the to-do drawer's "Finished to-dos" fold (RUS442's area). A landed merge is the proof a to-do was done, so HISTORY still shows finished work.

## Changes

**Tab order** (`processes/side_tab.rs`): reorder `IN_CHANNEL`, fix the doc comments that say "after INFO" and similar, and keep `labels_are_whole_in_the_room_a_channel_bar_gets` passing.

**Remember the pick** (`apps/channels/mod.rs`, `processes/mod.rs`): add `side_tab_picked: Option<SidePanelTab>` to `ChannelState`, next to `side_tab_before`. `show_side_tab` records the tab while a channel is open (through a small `ChannelState` method, since the field is private). `open_channel_by_id` shows `side_tab_picked.unwrap_or(ChannelMembers)`. `left_channel` runs after `open` is cleared, so restoring the agent tab does not overwrite the pick. `channels/mod.rs` is 482 lines, so the change is kept to a few lines. If it would pass 500, the accessor goes in `channels/side.rs`.

**History merges**: add a new `app/apps/channels/history/merges.rs` that builds `HistoryItem`s from `open_channel_queue()` entries in `MergeStateView::Merged`. `history/mod.rs` gains `HistoryKind::Merge` and an `entry: Option<String>` field on `HistoryItem`, set to `None` in `item()` and `typed_items()`. `channel_history()` merges the items newest first, and `jump_to_history_item` handles `Merge` by calling `open_merge_entry`. In `renderer/channel_history.rs`, `history_item` picks the dot by kind, `detail_text` gets the `Merge` arm, and `NO_MESSAGES` is reworded to cover merges.

**Tests** cover the new behavior:

- Order: update `chat_switching_and_channels_tab.rs`, `renderer/tests/channel_tasks.rs` (five tabs handed to the front end), `renderer/tests/channel_queue.rs` (rename `test_an_open_channel_lists_queue_right_after_info` to "right after members"), the `panel()` helper in `renderer/tests/channel_history.rs` (which finds the border left of INFO), and the desktop's `snapshot/side_bar_labels.rs` and `first_heading.rs`.
- Memory: new app tests show a fresh open on MEMBERS; picking QUEUE then switching to another channel shows QUEUE; leaving CHANNELS gives back the agent tab, and coming back shows QUEUE again; an agent-app tab picked outside a channel does not change the memory.
- Each section's content: a renderer test opens each of the five tabs in the order of the bar and asserts what each draws: a member name, a merge branch, a plan name, the channel description, and a history item.
- History merges: a merged entry is listed with its time and target under its day, newest first among the posts; queued and failed entries are not listed; a click opens the entry.

Then I run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh` from `repos/aura-harness`. I add the changelog fragment `repos/aura-harness/changelog.d/right-panel-members-queue-tasks-info-his-rus451.md` and ship with `git_ship`.

## What could go wrong

- Tests that click a tab by its column or assume INFO is second will fail after the reorder. A full `aura-ui-terminal` and `aura-desktop` test run finds them, and they are updated to the new order.
- Fixtures that hold a merged queue entry and also count HISTORY items (`wheel_every_list`, `list_padding`, `first_heading`) will see one more item. Their expectations change to match, rather than merges being hidden.
