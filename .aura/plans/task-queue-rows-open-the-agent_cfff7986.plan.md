---
name: Task queue rows open the agent
overview: Make each row of the channel's to-do drawer ("Working on N active") open the member doing it, through the same open-member path the MEMBERS list uses. Coordinator to-dos will carry the member's code instead of the shared role name, so the right agent opens.
created_at: 2026-12-03T07:17:02Z
author: ebc94d0067f64fee59a82577b6d9fb6268f67719af9f966449ff6364ca014946
model: claude/claude-opus-5-5
machine: aura-rus282-ebc9
todos:
- id: assigned-parser
  content: Add todo/assigned.rs in aura-exec-tools (ASSIGNED_TO, assigned_member, name_assignee) with tests
  status: pending
- id: assign-result
  content: Build assign_now's result from ASSIGNED_TO; test the code parses back
  status: pending
- id: agent-loop
  content: Apply name_assignee in aura-agent observe_task_results, with a state test
  status: pending
- id: history
  content: Apply name_assignee in aura-app todos_from_history, with a history test
  status: pending
- id: resolve
  content: Move assignee resolution to todo_drawer/assignee.rs; search members and archived members together
  status: pending
- id: open-path
  content: Add ChannelState::member_index and route open_assigned_agent in a channel through open_channel_member
  status: pending
- id: hover
  content: Light only drawer items whose agent resolves
  status: pending
- id: ui-tests
  content: Add channel_todo_drawer_agents.rs tests in aura-ui-terminal
  status: pending
- id: desktop-test
  content: Add desktop pointer test todo_rows_open_agent.rs
  status: pending
- id: ship
  content: Changelog entry, fmt, clippy, tests, file-size check, git_ship
  status: pending
---

# Task queue rows open the agent

Make each row of the channel's to-do drawer ("Working on N active") open the member doing it, through the same open-member path the MEMBERS list uses. Coordinator to-dos will carry the member's code instead of the shared role name, so the right agent opens.

## Todos

- [ ] Add todo/assigned.rs in aura-exec-tools (ASSIGNED_TO, assigned_member, name_assignee) with tests
- [ ] Build assign_now's result from ASSIGNED_TO; test the code parses back
- [ ] Apply name_assignee in aura-agent observe_task_results, with a state test
- [ ] Apply name_assignee in aura-app todos_from_history, with a history test
- [ ] Move assignee resolution to todo_drawer/assignee.rs; search members and archived members together
- [ ] Add ChannelState::member_index and route open_assigned_agent in a channel through open_channel_member
- [ ] Light only drawer items whose agent resolves
- [ ] Add channel_todo_drawer_agents.rs tests in aura-ui-terminal
- [ ] Add desktop pointer test todo_rows_open_agent.rs
- [ ] Changelog entry, fmt, clippy, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## What the panel is and why its rows open nothing

The "active task queue panel" in the desktop's channel view is the to-do drawer between the chat and the input. Its header reads `Working on 2 active · 1 done`, and each item has a task line and an agent line (`RUS282 · working 4m`). It has `+N more`, `Show less`, a fold toggle and a maximize button. In a channel it shows the coordinator's list. The desktop draws the terminal UI (`aura-ui-terminal`), so the fix goes there and in the session crates.

The drawer already handles clicks. `click_todo_item` in `app/todo_drawer/mod.rs` resolves the item's `assignee` with `find_assignee` and calls `open_assigned_agent`. It does nothing in a real channel because of what the assignee holds. The coordinator's `assign` tool starts new members with `agent: "rust-engineer"`, and `assign_task` (`aura-exec-tools/src/todo/mod.rs`) copies that role name into the todo's assignee. A channel has several `rust-engineer` instances, so `find_assignee` finds no unique match. The click opens nothing, and the agent line shows `rust-engineer` instead of a code.

There are also two smaller gaps:

- `open_assigned_agent` (`app/tasks/actions.rs`) is not the right side's path. When the agent is already on screen, it shows an "already open" toast instead of highlighting the member's row. It also skips archived members and sends them through `request_agent_switch`.
- Every item lights up under the pointer, including items given to no agent.

## Part 1: give the todo the member's code when `assign` returns

The new member's code is only known once the `assign` call returns. `assign_now` (`aura-app/src/event_loop/inbox/assignments.rs`) already answers `Assigned to {peer.agent.full()} (...)`, and `full()` is `CODE (name)`. The fix reads the code from that result and records it as the todo's assignee.

- Add a small module `aura-exec-tools/src/todo/assigned.rs`, re-exported from `todo/mod.rs`. It holds:
  - `pub const ASSIGNED_TO: &str = "Assigned to "`.
  - `assigned_member(result) -> Option<&str>`: the first token after `ASSIGNED_TO`, only when it is ASCII alphanumeric and followed by ` (`.
  - `name_assignee(current, tool, args, result) -> Option<Vec<TodoItem>>`: for an `assign` call with a `todo_id` (use `task_todo`), set that todo's assignee to the parsed code. Return `None` when nothing changes.
- In `assign_now`, build the sentence from `ASSIGNED_TO` so the writer and the parser stay paired.
- In `aura-agent`, `observe_task_results` (`agent_loop/state/mod.rs`) applies `name_assignee` for results that are not errors, before the existing `task`-report branch, and emits todos when something changed.
- In `aura-app`, `todos_from_history` (`event_loop/agents/mod.rs`) gets the same step in its `ToolResult` arm, so a resumed coordinator keeps the codes. Pull the arm into a named helper so the function stays under 50 lines.
- `assign` with `to: CODE` already records the code. The `task` tool's subagents are out of scope.

## Part 2: one open path, on the right side's terms

- Move the assignee resolution (`todo_agent`, `assignee_agent`, `find_assignee`) out of `app/todo_drawer/mod.rs`, which is at 466 lines, into a new `app/todo_drawer/assignee.rs`. Have it search the open channel's members and archived members together, then every agent. `find_assignee` takes an iterator of `&AgentSummary` so the role-name fallback still requires exactly one match across all of them. Finished items then resolve to their archived member.
- Add `ChannelState::member_index(id)` in `apps/channels/archive.rs`. It returns the MEMBERS index of a member, or `members.len() + 1 + at` for an archived one, which is the numbering `member_at` reads.
- `open_assigned_agent`: when a channel is open and the agent is one of its members (archived included), call `open_channel_member(index)`. That is the call a MEMBERS click makes. It highlights the row, shows the member's chat in the chat panel and needs no switch if the member is already on screen. It also shows no "already open" toast, and the coordinator goes back to the channel's chat. Outside a channel, or for a non-member, the current behavior stays. TASKS rows inside a channel share this path and get the same behavior.

## Part 3: what the drawer lights and takes

- **Decision:** an item whose assignee resolves to no agent does not look clickable. It is not lit under the pointer, and a press on it does nothing. The drawer still takes that press, as it does today, so the press does not start anything else.
- In `hover_todo_drawer`, set `hovered_item` only for a hit whose assignee resolves (`assignee_agent`). The renderer already fills both lines of the hovered item. That matches the fill a MEMBERS row gets, so no renderer change and no cursor change are needed.
- Controls keep doing their own thing. `todo_drawer_mouse` checks maximize, `Show less`, `+N more`, the history row and the header toggle before `click_todo_item`, and an item's hit rectangle covers only its own lines. Right clicks never reach the item handler. Tests pin this down.

## Tests

- In `aura-exec-tools` todo tests:
  - `assigned_member` reads `RUS282` from `Assigned to RUS282 (rust-engineer #282) (new member).` and returns `None` for other text.
  - `name_assignee` turns `rust-engineer` into `RUS282`.
  - An error result, a `task` call and a call with no `todo_id` change nothing.
- In `aura-agent`, a state test checks that an `assign` call plus its result leaves the todo assigned to the code.
- In `aura-app`:
  - In `agents/history_tests.rs`, `todos_from_history` over an `assign` tool use and its result gives the code.
  - In `inbox/tests/assignments.rs`, `assigned_member` of the assign result is the new member's code.
- In `aura-ui-terminal`, add a new `app/tests/channel_todo_drawer_agents.rs` with its `mod` line in `app/tests/mod.rs`. Use a channel with two members of definition `rust-engineer`. It checks that:
  - Clicking an item assigned `RE37` on either of its lines opens that member: the switch request goes out, `member_chat` is set and `selected_channel_member` points at its row.
  - The same click on the member already on screen sends no switch and shows no toast, the same as its MEMBERS row.
  - An item of an archived member opens that member's chat.
  - An item with no agent, or one assigned the ambiguous `rust-engineer`, is not lit and opens nothing.
  - `Show less`, `+N more` and the header toggle do their own job without switching.
- In `aura-desktop`, add `src/shell/pointer/tests/todo_rows_open_agent.rs` and register it in `tests/mod.rs`. With the coordinator's to-dos in an open channel, with the grid chat and the native chat, `click_on` an item's text puts that member on screen (`tabs.front().tui.active_agent_id()`). Clicking `Show less` does not.

## Shipping

Work on the current branch `aura/task-queue-rows-open-the-agent-rus282`. It is fresh and only behind main, so pull main first. Add `repos/aura-harness/changelog.d/task-queue-rows-open-the-agent-rus282.md` (`##### Fixed`). It says that clicking a row of a channel's to-do drawer opens the member doing it, as its MEMBERS row does, and that coordinator to-dos now name the member's code.

From `repos/aura-harness`, run `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test` for `aura-exec-tools`, `aura-agent`, `aura-app`, `aura-ui-terminal` and `aura-desktop`, then `bash scripts/check_file_size.sh`. Then `git_ship`.

Others are working nearby. RUS280 is changing the agent rows' status line, possibly in `renderer/todo_drawer/rows`, and RUS277 is building shared row components. This plan leaves the renderer alone, so overlap stays small. Take main as it lands.
