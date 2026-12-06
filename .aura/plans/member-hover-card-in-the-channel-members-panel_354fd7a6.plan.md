---
name: Member hover card in the channel MEMBERS panel
overview: Pointing at a member's name in a channel's MEMBERS side tab opens a card with its task (title and description), its todos with their states and how many messages wait in its queue, drawn by the terminal UI and shown by the desktop from the same cells, reusing RUS431's channel card frame.
created_at: 2026-12-05T02:11:09Z
author: 0f81fa4376fea7ad40d486edd4a8246054714326fc100143575a4442916dec40
model: claude/claude-opus-5-5
machine: aura-rus433-0f81
todos:
- id: base
  content: Start the task branch, fetch main, merge RUS431's branch if it is not on main yet
  status: pending
- id: model
  content: Add aura_ui::member_card (MemberTaskView, MemberCard, empty states) and AgentSummary::task, with unit tests
  status: pending
- id: hub
  content: 'aura-app: Owed/SavedOwed brief, Inbox::assigned_tasks, channels/member_tasks fill after workspaces::fill, tests'
  status: pending
- id: tui-app
  content: 'Terminal app: HoverTarget::ChannelMemberName, name hit-test, hovered_channel_member_card, App::hud_of, row lighting'
  status: pending
- id: tui-card
  content: 'Terminal renderer: extract hover_card frame from channel_active_card, add member_card render in render_popups'
  status: pending
- id: tui-tests
  content: 'Terminal tests: contents, empty states, placement, closing (leave, clear_hover, modal, member gone)'
  status: pending
- id: desktop
  content: 'Desktop snapshot test for the member card: opens, same_both_ways, closes on leave and pointer_left'
  status: pending
- id: docs
  content: design-system.md entries and decision, STYLEGUIDE.md section, changelog fragment
  status: pending
- id: ship
  content: fmt, clippy -D warnings, crate tests, file-size check, then git_ship
  status: pending
---

# Member hover card in the channel MEMBERS panel

Pointing at a member's name in a channel's MEMBERS side tab opens a card with its task (title and description), its todos with their states and how many messages wait in its queue, drawn by the terminal UI and shown by the desktop from the same cells, reusing RUS431's channel card frame.

## Todos

- [ ] Start the task branch, fetch main, merge RUS431's branch if it is not on main yet
- [ ] Add aura_ui::member_card (MemberTaskView, MemberCard, empty states) and AgentSummary::task, with unit tests
- [ ] aura-app: Owed/SavedOwed brief, Inbox::assigned_tasks, channels/member_tasks fill after workspaces::fill, tests
- [ ] Terminal app: HoverTarget::ChannelMemberName, name hit-test, hovered_channel_member_card, App::hud_of, row lighting
- [ ] Terminal renderer: extract hover_card frame from channel_active_card, add member_card render in render_popups
- [ ] Terminal tests: contents, empty states, placement, closing (leave, clear_hover, modal, member gone)
- [ ] Desktop snapshot test for the member card: opens, same_both_ways, closes on leave and pointer_left
- [ ] design-system.md entries and decision, STYLEGUIDE.md section, changelog fragment
- [ ] fmt, clippy -D warnings, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## Where this builds from

RUS431's channel card (branch `aura/active-agent-count-hover-card-on-channel-rus431`, commit `44332a7195`) is still not on `origin/main`. After `git_start_task` I fetch main. If main does not have that commit, I merge RUS431's branch into mine so I can build on its card. `git_ship` pulls main again before shipping.

"Members panel" here means the MEMBERS side tab that is open while a channel is (`renderer/channel_side.rs`, `app/apps/channels/side.rs`). Task, todos and queued messages are channel-member ideas, and RUS431's card is the channel one. The Kernel panel's MEMBERS tab is left alone.

## What data reaches the UI, and what has to be added

- **Todos and the queue already reach the UI for every agent.** The hub sends `ForAgent { SetTodos }` and `ForAgent { SetQueue }` (`hud::send_queued`) as they change, whether or not the agent is on screen. The terminal keeps them in each agent's `Hud`: `App::hud` for the agent on screen, `AgentView::hud` for the others, and it keeps that HUD even after it sheds the chat. I add one accessor, `App::hud_of(agent_id)` in `app/agent_views.rs`, and the card reads `todos` and `queue.len()` from it. Known gap: after a restart, a member's todos show only once its list changes or its chat is opened. The plan records this as a decision.
- **The task description is new data.** The task title is the assignment's subject, which `title_member` already saves as the member's title. The brief, though, is only in the member's conversation. As RUS431 did with `workspace`, I add `task: Option<MemberTaskView>` to `AgentSummary` (`aura-ui/src/events/views/agents.rs`). `MemberTaskView { title, description }` uses serde defaults, so older payloads still parse.

On the hub (aura-app):
- `inbox::Owed` gets a `brief: String`, filled only for `InboxKind::Assignment` in `messages.rs` `Envelope::file` from `letter.text`, cut to 600 characters. `SavedOwed` keeps it with `#[serde(default, skip_serializing_if = "String::is_empty")]`, and `saved/snapshot.rs` maps it both ways, so it survives a restart. The existing struct literals in the `follow_up.rs` and `saved/tests.rs` tests get the new field.
- `Inbox::assigned_tasks()` returns, for each member, the assignment it is working on: the one it has `taken`, else its oldest one not withdrawn.
- A new `channels/member_tasks.rs` has `fill(hub, &mut summaries)`. `send_channels_with` in `channels/list.rs` calls it right after RUS431's `workspaces::fill`. The agent list resends the channels whenever an assignment is made or a turn ends, so the card follows. Once the member reports, the owed entry is gone and the card says `No task`.

## The shared model

A new module `aura-ui/src/member_card.rs` sits beside `workspace.rs` and is just as renderer-agnostic. It holds `MemberTaskView` and `MemberCard::new(member, todos, queued)`, which returns:
- the heading: code plus permanent agent, or the name;
- the task: `member.task`, or for a subagent its `subtitle` with no description;
- the todos (at most 8, plus a count of the hidden ones);
- the queued count.

It also has the empty-state texts `NO_TASK` ("No task"), `NO_TODOS` ("No todos") and `queued_text(n)` ("Nothing queued", "1 message queued", "3 messages queued"), and `todos_heading` ("Todos · 2 of 5 done"). Unit tests cover these and the serde round trip.

## Terminal: hover target, card, placement

- **Hover target.** A new `HoverTarget::ChannelMemberName(index)` in `app/hit_targets.rs`. A new `app/apps/channels/member_card.rs` adds `channel_member_name_at(column, row)`. It matches only the name cells on a listed member's first row: from `ROW_INSET + depth * (AURA_WIDTH + 2) + AURA_WIDTH + 1` for the name's display width. Section headings and system rows (merge runner, supervisor) don't match, and neither do archived rows. The same file adds `hovered_channel_member_card()`, which returns the member, its screen row and the rows' area while the pointer is on the name and the row is on screen.
- **Wiring.** `processes/mod.rs` `hovered_side_panel` tries the name first, then the row. `panel_input.rs` `hover_pane` and `kind_of` treat the new target like `ChannelMemberRow`, so the desktop lights the row. `channel_side.rs` `member_item` also lights the row for it.
- **Shared card frame.** I move RUS431's frame out of `renderer/channel_active_card.rs` into a new `renderer/hover_card.rs`: the `MIN_WIDTH`/`MAX_WIDTH`/`FRAME_*` constants, `place` (kept on screen) and `draw`, which draws a rounded `card_border` round `card_fill` with `Clear`. The channel card uses it unchanged, and its `place` test moves along with it.
- **The member card.** A new `renderer/member_card.rs`:
  - The heading is the code in `muted` and the agent in `text`, then a blank line.
  - Next comes the task title in `text`, bold. Under it, the description in `muted`, wrapped with `components::wrap_title` to at most 4 rows and ending in `…`. With no task, it shows `No task` in `muted`.
  - Then a blank line and the todos: the heading in `muted`, then each item as `plans::marker` in `marker_color` plus its text in `todo_style`, and `+N more` when items are hidden. With no todos, it shows `No todos`.
  - Then a blank line and the queue line: `text` when above 0, `muted` for `Nothing queued`.
  - Width is `MAX_WIDTH`, clamped to the room left of the panel (at least `MIN_WIDTH`) and to the screen. The card's right edge is one column left of the MEMBERS rows, its top on the member's row, and `place` keeps it on screen. Lines past the screen's height are cut.
  - It is drawn from `render_popups` after the channel card. It returns early under a modal, like the channel card.
- **Closing.** The card closes the same ways the channel card does. Leaving the name changes the hover target. Leaving the window clears it (`clear_hover`). A modal stops the drawing. A member that leaves the list ends the card, because the target no longer resolves.

## Desktop

The desktop shows the terminal's grid over the hosted chat, as it does for the channel card (`drop_covered_chat`), so it needs no drawing code. A new snapshot test `aura-desktop/src/shell/snapshot/member_card.rs` checks four things: the pointer on a member's name opens the card (title, part of the description, todo markers, "2 messages queued"); `same_both_ways` holds; moving onto the code closes it; `pointer_left` closes it.

## Tests

- **aura-ui:** `MemberCard::new` with full and empty inputs, the subagent fallback, `queued_text` and the serde defaults.
- **aura-app:** an owed assignment's brief and title come back from `assigned_tasks`, preferring the taken one, and a withdrawn one doesn't count. The saved snapshot keeps `brief`, and a file without it still reads. `member_tasks::fill` sets `task` for the right member.
- **Terminal** (`renderer/tests/member_card.rs` and app tests):
  - Name cells hit and the code or second row miss.
  - The card shows the title, description, todo markers and states, and the queued count.
  - The empty states: an idle member with no task, no todos and nothing queued.
  - Placement: the right edge is left of the panel, the top is on the member's row, and the card stays on screen on a narrow or short screen.
  - Closing: on the code, after `clear_hover`, under a modal, and when the member leaves the list.
- **Desktop:** as above.

## Docs and rules

- `docs/design-system.md`: an entry for the `MemberCard` model and the shared `hover_card` frame, plus a Decisions entry: the channel MEMBERS tab only, the name cells only, the brief from the owed assignment, todos and queue from the HUD, and the restart gap.
- `aura-ui-terminal/STYLEGUIDE.md`: a section with a text drawing of the card.
- `changelog.d/member-hover-card-in-members-panel-rus433.md`.
- Every file stays under 500 lines and every function under 50. `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and the crates' tests run in `repos/aura-harness`, then I call `git_ship`.
