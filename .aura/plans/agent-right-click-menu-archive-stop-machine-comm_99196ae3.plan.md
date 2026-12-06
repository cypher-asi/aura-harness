---
name: 'Agent right-click menu: archive, stop, machine commands'
overview: Right-clicking an agent in a channel's MEMBERS panel or in its chat view (the chat's header bar, a sender's avatar or an agent code) opens the app's standard context menu. It lists only the actions that apply to that agent's state and placement. Each action uses an operation the app already has, and the destructive ones ask for `y` first. This works in both the terminal UI and the desktop app.
created_at: 2026-12-06T00:15:17Z
author: 24979513f4a6dba4d0e9b50dd9426d358275398533163c9dff103b03d6c206b8
model: claude/claude-opus-5-5
machine: aura-rus509-2497
todos:
- id: start
  content: Start a fresh branch with git_start_task (agent right-click menu)
  status: pending
- id: model
  content: 'Add app/agent_menu module: AgentAction, AgentFacts, agent_actions, facts_of(id), run_agent_action and the y confirmation; wire MenuTarget::AgentActions / MenuItem::AgentAction into context_menu'
  status: pending
- id: members
  content: Open the menu from channel MEMBERS rows (programmed rows keep their instance menu)
  status: pending
- id: chat
  content: 'Open the menu from the terminal chat: header bar, sender avatars and agent code links; public open_agent_menu / open_chat_bar_menu'
  status: pending
- id: desktop
  content: 'Desktop: agent menu from native chat links/avatars and a right press on the chat bar'
  status: pending
- id: tests
  content: 'Tests: action table per state, MEMBERS and chat app tests, desktop pointer tests'
  status: pending
- id: verify
  content: Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check; module docs
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# Agent right-click menu: archive, stop, machine commands

Right-clicking an agent in a channel's MEMBERS panel or in its chat view (the chat's header bar, a sender's avatar or an agent code) opens the app's standard context menu. It lists only the actions that apply to that agent's state and placement. Each action uses an operation the app already has, and the destructive ones ask for `y` first. This works in both the terminal UI and the desktop app.

## Todos

- [ ] Start a fresh branch with git_start_task (agent right-click menu)
- [ ] Add app/agent_menu module: AgentAction, AgentFacts, agent_actions, facts_of(id), run_agent_action and the y confirmation; wire MenuTarget::AgentActions / MenuItem::AgentAction into context_menu
- [ ] Open the menu from channel MEMBERS rows (programmed rows keep their instance menu)
- [ ] Open the menu from the terminal chat: header bar, sender avatars and agent code links; public open_agent_menu / open_chat_bar_menu
- [ ] Desktop: agent menu from native chat links/avatars and a right press on the chat bar
- [ ] Tests: action table per state, MEMBERS and chat app tests, desktop pointer tests
- [ ] Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check; module docs
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## What exists today

Every right-click menu goes through the one `ContextMenu` in `crates/ui/aura-ui-terminal/src/app/context_menu/`: a `MenuTarget`, a list of `MenuItem`s, labels in `open.rs` and the run step in `run.rs`/`lists.rs`. The desktop app sends right clicks on panels to the terminal UI (`send_mouse`), and draws the menu from that UI's state. A channel's QUEUE menu (`apps/channels/queue_menu.rs`) is the closest model: a row menu returned from `side_row_menu`, with an action type whose label it reads.

The operations the UI can already send for an agent, all keyed by agent id:

| Action | Event | Notes |
|---|---|---|
| Stop its turn or start | `UiEvent::Cancel(id)` | cancels a running turn; a coordinator's stop of a booting member uses the same cancel |
| Archive | `UiEvent::ArchiveAgent(id)` | stops busy work, destroys a cloud member's machine; refused for another user's cloud agent |
| Unarchive | `UiEvent::RestoreAgent(id)` | |
| Pull changes, sleep, wake, destroy machine | `UiEvent::HostAction { agent_id, action }` | `handle_host_action` takes any agent id; Destroy asks twice in the agent's chat, the first time listing what it loses |
| Move back to this machine | `UiEvent::SetPlacement { agent_id, Local }` | refused while busy |
| Machine status | `/cloud status` shows the HOST side tab | only for the agent on screen, and HOST is not a channel side tab |

**Missing, so not built (reported to COO2):** the UI cannot retry a held member or replace a member's machine. `retry` exists only in the coordinator's `manage_members` and `cloud_replace` only as a coordinator tool (`aura-app/src/event_loop/coordinator_view/members/desk.rs`). The menu will not show Retry or Replace machine. Exposing them would need a new `UiEvent` and handling in the app, which is new backend wiring.

## The menu

A new module, `crates/ui/aura-ui-terminal/src/app/agent_menu/`, holds the agent menu:

- `AgentAction`: `OpenChat`, `Stop`, `Archive`, `Unarchive`, `PullChanges`, `SleepMachine`, `WakeMachine`, `MachineStatus`, `RunHere`, `DestroyMachine`. Each has a label without "…" ("Open chat", "Stop", "Archive", "Unarchive", "Pull changes", "Sleep machine", "Wake machine", "Machine status", "Run on this machine", "Destroy machine") and `asks_first()`, which is true for Stop and Archive.
- `AgentFacts`: what the menu reads about the agent. That is whether it is archived, whether it is busy (`running`, `starting`, `waiting` or `reconnecting`), whether it is a channel's coordinator, whether it is on screen, whether HOST can show here (not in the channels app), and its cloud state when it runs in the cloud (asleep, and whether it is the signed-in user's own).
- `agent_actions(&AgentFacts) -> Vec<AgentAction>` is a pure function, so a table of states tests it. The rules are below. Anything that does not apply is left out, not greyed.
  - Open chat: whenever the agent is not on screen.
  - Archived: Unarchive only; the machine is gone.
  - Stop: whenever the agent is busy.
  - Archive: unless it is a coordinator or another user's cloud agent.
  - Own cloud machine: Pull changes. Wake machine when asleep, else Sleep machine. Machine status when on screen and HOST can show. Run on this machine when not busy. Destroy machine.
  - Another user's cloud agent: no machine commands, because the app refuses them.
  - Held: the same as the idle or running row; there is no Retry.

`context_menu/mod.rs` gets `MenuTarget::AgentActions(String)` (the agent by id) and `MenuItem::AgentAction(AgentAction)`. `open.rs` reads its label from the action, as `QueueAction` does. `lists.rs` routes the target to `run_agent_action(action, &id)`, which does the following:

- Stop and Archive set `pending.agent_action = Some((action, id))` and show "Stop RUS37? Press y to confirm" (or "Archive …"), using the code or else the name. A new `handle_pending_agent_action` in `keys/normal.rs`'s confirmation chain sends `Cancel` or `ArchiveAgent` on `y` and cancels on anything else. It is cleared with the other pending confirmations in `set_agents_tab` and `clear_pending_confirmations`, following `archive_channel`.
- Unarchive sends `RestoreAgent`. Outside the channels app it also switches to Projects, as the Archive tab's Unarchive does; in a channel it stays put.
- Pull, Sleep, Wake and Destroy send `HostAction` with the agent's own id. Destroy relies on the app's own two-step confirmation in the chat rather than a second `y` prompt.
- Run on this machine sends `SetPlacement` Local, through `request_placement` when the agent is the one on screen so the footer switch shows the move.
- Machine status shows the HOST side tab. Open chat opens the member through `open_channel_member` when it is in the open channel's MEMBERS, else through `open_agent_link`.

## Where it opens

- **Channel MEMBERS (terminal and desktop):** `side_row_menu` gets `SidePanelTab::ChannelMembers => self.channel_member_menu_at(column, row)`. It highlights the row and returns the agent menu; a programmed member's row returns its existing instance menu (Open, Stop), and section headers get none. The desktop already sends right clicks on side panel rows to the terminal UI, so it gets the menu without new code.
- **The agent's chat in the terminal:** in `panel_menu`, the `Pane::Chat` arm calls a new `open_chat_agent_menu(column, row)`. It handles three things:
  - an agent code link or sender avatar under the pointer (`link_at`, `avatar_link_at` with `agent_link_id`): that agent's menu;
  - the chat's header bar (`areas.chat_tabs`): the menu of the agent the bar names. That is a member's chat in a channel, or the agent on screen in an app with agent tabs. There is none under a view over the chat or on the channel's own chat;
  - anything else returns false, so the text menu opens as before.
- **The agent's chat in the desktop app:** the window draws the chat and its bar itself.
  - In `shell/pointer/chat.rs`, `open_chat_menu` opens the agent menu through a new public `App::open_agent_menu(agent_id, column, row)` when the hit is an agent link or avatar. The avatar is a `ChatHit::Link` whose URL is `aura-agent:`.
  - In `shell/pointer/press.rs`, `chrome_press` handles a right press on the chat panel's bar (`chrome::Hit::Bar(Pane::Chat)` or a tab of it) through a new public `App::open_chat_bar_menu(column, row)`.

The menu is sized and drawn by the shared component, with no widths set here. RUS506's zui batch 8 moves menus onto kit `Menu` views; this adds only a target and items, so it follows along.

## Tests

- `agent_menu/tests.rs`: a table of `AgentFacts` to the expected actions. It covers local idle, local running, a local start in progress, cloud idle awake, cloud asleep, cloud running, another user's cloud agent, held on a plan limit (idle and running), archived (local and cloud) and a coordinator.
- `app/tests/agent_menu.rs`, in the crate's existing app test module:
  - Right-clicking a MEMBERS row lists the items for that member's state.
  - Archive and Stop send nothing before `y`, send `ArchiveAgent` or `Cancel` with the member's id after it, and nothing after `n`.
  - Unarchive on an archived member sends `RestoreAgent` and stays in the channel.
  - On a cloud member, Wake machine and Destroy machine send `HostAction` with the member's id, not the agent on screen's.
  - Right-clicking a member chat's header bar, or an agent code in the chat, opens that agent's menu; plain chat text still opens the text menu.
- `aura-desktop/src/shell/pointer/tests/agent_menu.rs`:
  - A right click on a MEMBERS row opens the menu, and Archive followed by `y` sends `ArchiveAgent`.
  - A right click on an agent code in the window-drawn chat opens that agent's menu.
  - A right click on the chat bar over a member's chat opens its menu.

## Checks and shipping

From `repos/aura-harness`, run the following:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

`context_menu/mod.rs` is near 500 lines, so the new types live in `agent_menu/`. Then update the module docs in `context_menu/mod.rs` to name the agent menu, add `repos/aura-harness/changelog.d/agent-right-click-menu-rus509.md`, and ship with `git_ship`.

## Decisions

- Retry and Replace machine are left out because the UI has no operation for them. The report says so, and a follow-up would add a `UiEvent` that routes them to the coordinator's member desk.
- Stop and Archive ask for `y`, like Archive channel. Destroy machine uses the app's own two-step confirmation in the chat instead of a third prompt. The non-destructive commands run at once.
- The projects list's existing agent menu (Open, Collapse, Archive, Remove project) is left as it is, since the request names the MEMBERS panel and the agent view.
- Machine status shows only for the agent on screen outside channels, because HOST shows only that agent and is not a channel side tab.
