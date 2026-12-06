---
name: Send to channel from the right-click menu
overview: 'Add a "Send to channel ▸" submenu to queued messages, sent messages (with Stop for a running one), TASKS rows and the chat''s plan-card to-dos. Picking a channel moves the item to that channel''s coordinator, and the source chat keeps a greyed "moved to #channel" marker. It works in the terminal UI and the desktop app.'
created_at: 2026-12-06T02:01:32Z
author: cbadb06f1c3457b497bd78ad8f68ab19f3f8b3efbbbffe8fbdeceb8b602d6257
model: claude/claude-opus-5-5
machine: aura-rus535-cbad
todos:
- id: protocol
  content: Add ChannelMove/MoveItem/MovedTo, UiEvent::SendToChannel, ChannelCommand::Moved, MessageData::moved, TodoView::moved_to in aura-ui
  status: pending
- id: todo-lines
  content: Add todo_added and todo_moved user-edit lines with tests in aura-exec-tools
  status: pending
- id: backend
  content: Handle SendToChannel in aura-app channels/moves.rs, refactor todos apply_note, split chat_notes and add Moved notes, with tests
  status: pending
- id: ui-menus
  content: Split context_menu/mod.rs, add SendToChannel/Stop items, channel submenu and hooks for queued, sent, TASKS and plan-card rows
  status: pending
- id: ui-render
  content: Store and draw moved messages and moved to-dos greyed with an aura-channel link that opens the channel
  status: pending
- id: ui-tests
  content: 'Terminal tests: submenu order, keyboard path, running item disabled, stop-then-move, moved marker'
  status: pending
- id: desktop
  content: 'Desktop: user-block menu and plan-card to-do spot, with tests'
  status: pending
- id: docs
  content: Document decisions in docs/todo-and-queue-edits.md and write the changelog.d entry
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, file-size check and affected crate tests, then git_ship
  status: pending
---

# Send to channel from the right-click menu

Add a "Send to channel ▸" submenu to queued messages, sent messages (with Stop for a running one), TASKS rows and the chat's plan-card to-dos. Picking a channel moves the item to that channel's coordinator, and the source chat keeps a greyed "moved to #channel" marker. It works in the terminal UI and the desktop app.

## Todos

- [ ] Add ChannelMove/MoveItem/MovedTo, UiEvent::SendToChannel, ChannelCommand::Moved, MessageData::moved, TodoView::moved_to in aura-ui
- [ ] Add todo_added and todo_moved user-edit lines with tests in aura-exec-tools
- [ ] Handle SendToChannel in aura-app channels/moves.rs, refactor todos apply_note, split chat_notes and add Moved notes, with tests
- [ ] Split context_menu/mod.rs, add SendToChannel/Stop items, channel submenu and hooks for queued, sent, TASKS and plan-card rows
- [ ] Store and draw moved messages and moved to-dos greyed with an aura-channel link that opens the channel
- [ ] Terminal tests: submenu order, keyboard path, running item disabled, stop-then-move, moved marker
- [ ] Desktop: user-block menu and plan-card to-do spot, with tests
- [ ] Document decisions in docs/todo-and-queue-edits.md and write the changelog.d entry
- [ ] Run fmt, clippy -D warnings, file-size check and affected crate tests, then git_ship

<!-- end of generated header: edit below -->

## How things work today

A channel's chat is its coordinator's chat. A message typed there is `UiEvent::UserMessage` to the coordinator, and `ui_events/chat.rs::user_message` routes it (member mentions, then `deliver_with_attachments`). While the coordinator is busy, the message waits in `state.queued`, the per-agent `WorkQueues` in `event_loop/queue/mod.rs`, under a stable id. The UI shows the waiting messages as rows docked under the chat, and those rows already have a right-click menu (Edit, Delete) in `aura-ui-terminal/src/app/context_menu/dock.rs`. A channel's to-do list is its coordinator's todo list (`open_todos.rs`). The user's hand edits to a list go through `UiEvent::EditTodo` → `ui_events/todos.rs`: applied at once to an agent at rest, steered into a running turn, or refused with `NOT_NOW`. The note lines they use live in `aura-exec-tools/src/todo/by_user.rs`. `UiEvent::Cancel(agent)` stops only that agent's turn: the channel's members keep running.

The app has one right-click menu (`context_menu/mod.rs`), and the shared menu component draws it in both front ends. It already has submenus ("Move to workspace", "Move to group") with full keyboard support: Up and Down, Right or Enter opens the submenu, Left or Esc closes it. The desktop draws that menu from the same `App`. The desktop draws the chat itself, though, so it has to report right-clicks on chat blocks to the `App` (`aura-desktop/src/shell/pointer/chat.rs`). zui-kit's `menu` has no submenu yet. Our menu component (`aura-ui-widgets/src/components/menu`) does, and RUS531 is moving it onto zui. **Decision: reuse the existing app submenu, as "Move to group" does, and add no new primitive.** The item then moves to zui along with every other menu, and no app code draws a box of its own.

## The protocol

A new module, `aura-ui/src/events/channel_move.rs`, holds the shared types. They take the same derives as their siblings, the TypeScript ones included:

```rust
pub struct ChannelMove { pub agent_id: String, pub channel_id: String, pub item: MoveItem }
pub enum MoveItem {
    Queued { id: u64 },                       // a queued message of agent_id
    Sent { text: String, at_ms: u64 },        // a sent user message whose turn isn't running
    Todo { todo_id: String, text: String },   // a to-do on agent_id's list
}
pub struct MovedTo { pub channel_id: String, pub slug: String }
```

- Add `UiEvent::SendToChannel(ChannelMove)` with a one-line doc. `event.rs` is at 498 lines, so it must stay within 500.
- Add `ChannelCommand::Moved { agent_id, text, at_ms: Option<u64>, to: MovedTo }`. With `at_ms`, it marks the sent user row of that time. Without it, it adds a greyed user row (a queued message that was never in the chat).
- Add `MessageData::moved: Option<MovedTo>` with `#[serde(default)]`, and fill in `moved: None` at the struct literals that don't use `..`.
- In `TodoView`, add `moved_to() -> Option<&str>`, which reads the ` (moved to #slug)` suffix. This follows how the needs-you suffix is read, so no new field spreads through the 94 literals.

## The backend: `event_loop/channels/moves.rs`

`ui_events/mod.rs` routes `SendToChannel` to a new handler. It resolves the target channel to its coordinator. It refuses, with a warning in the source chat, a target that is unknown or archived, or that is the source agent's own channel. Then it handles each kind of item:

- **Queued message.** It checks `queued.text_of(agent, id)` first: only a waiting message moves. Then it removes the entry. If the entry is gone, it warns "That message already started; stop it, then move it". It settles the dropped inbox requests the way `remove` does, using a new `MOVED_BY_USER` reason. A text-only message goes to the target through the same `user_message` routing as a typed one. A message with attachments is submitted as `Work::Prompt { Prompt::typed(text, staged), shown: false }`, because the staged refs are app-wide. Then it resends the source queue.
- **Sent message.** It refuses while the source agent has a turn running (`hub.is_running || cloud.is_running`), with the warning "Stop the running turn first, then move the message". Otherwise it delivers the text to the target in the same way.
- **To-do.** It refuses while the item is in progress and its agent's turn runs. It adds the item to the target coordinator's list with a new `<todo_added content="…"/>` line. Then it marks the source item with `<todo_moved todo_id="3" to="#slug"/>`, which sets it Cancelled and appends ` (moved to #slug)`. Both lines go through `todos.rs`, refactored into `apply_note(state, agent, note) -> Applied | Steered | NotNow`. A target that is `NotNow` gets the note as a harness prompt, which its loop applies the way it applies reports. A source that is `NotNow` gets a warning, so nothing disappears silently.
- **The marker.** For a message, the handler sends `ChannelCommand::Moved` to the source agent's chat and records it in chat notes, so a rebuilt chat keeps it. For a to-do, the list it sends back already carries the marker.

`aura-exec-tools/src/todo/by_user.rs` gains `UserEdit::MoveOut { to }` and `UserEdit::Add(content)`, together with their lines, `apply_user_line` support and unit tests. An added item takes the next free numeric id.

`chat_notes.rs` is 480 lines, so it becomes `chat_notes/mod.rs`, with the new code in `chat_notes/moved.rs`. A new `Note::Moved { text, to, sent_at_ms }` is handled two ways on a rebuild:
- Without `sent_at_ms`, the note becomes a user `MessageData` with `moved` set, placed by time.
- With `sent_at_ms`, the note marks the history's user message with the same text whose timestamp is closest, within 10 minutes. If no message matches, the note is inserted as its own row.

## The menus in `aura-ui-terminal`

`context_menu/mod.rs` is at 487 lines. To make room, `WorkspaceTarget`, `WorkspaceMove` and `Workspaces` move into `workspace.rs`. After that, the file gains these:
- `MenuItem::SendToChannel` (which has a submenu) and `MenuItem::StopTurn`.
- `SubmenuEntry::Channel(String)`.
- `MenuTarget::Sent { message: u64 }` and `MenuTarget::PlanTodo { message: u64, todo: usize }`.

The logic lives in a new `context_menu/channel_move.rs`. Its behaviour:

- **Which channels the submenu lists.** It shows every channel except the source's, in sidebar order. That order is groups in their order with each group's channels in list order, then the ungrouped channels. It ignores folds, which a new helper in `apps/channels/rows.rs` handles, and leaves out archived channels. The source channel is the one whose coordinator or member is the agent holding the item. A plain agent's chat lists every channel.
- **Running items.** A running item shows "Send to channel" disabled, with the detail "stop it first". A sent message counts as running while its chat's agent works. A to-do counts as running while it is in progress and its agent is `running`.
- **Stop.** The newest user message, and a running to-do, get `Stop`. It sends `UiEvent::Cancel` for the agent holding the item and stops only that turn.
- **Moved items.** An item already marked moved has no "Send to channel".
- **Picking a channel.** It sends `UiEvent::SendToChannel` and closes the menu. The UI waits for the backend before it marks anything.

Each kind of item hooks in as follows:

- **Queued rows.** `dock.rs` gets Edit, then Send to channel, then Delete (`label()` is extended). The queue panel's keys gain Menu, or Shift+F10, which opens the selected entry's menu at its row. With that, the menu and its submenu can be reached without a mouse.
- **TASKS rows.** In `tasks/actions.rs::task_menu_at`, a `Todo` or `Item` row whose agent and to-do id resolve gets Send to channel, and Stop when it runs. An `Item` resolves to the task's agent and the item's id. A plan `Todo` resolves to the agent building that plan, when there is one. Otherwise the item is not offered.
- **The chat.** In the terminal, `right_click` looks up the chat line under the pointer in a line-to-message map, which is recorded the same way the plan card's `ToggleRow`s are. On a user message, it opens a menu with Copy (when text is selected), Stop and Send to channel. On a to-do row of an open plan card, it opens a `PlanTodo` menu. That to-do's id and text come from the `create_plan` arguments at that index, and its state comes from the agent's list. RUS527's plan-card styling is left alone; only the row map is added.
- **Rendering.** `Message` stores `moved`. `message/mod.rs` is at 494 lines, so its `Clone` impl moves to its own file. `renderer/chat_lines` draws a moved message's text in the muted colour, with a line under it, `↪ moved to #slug`, linked to `aura-channel:<id>`. The doc the desktop paints is built by the same code, so the desktop needs no painter change. `chat_links.rs::open_link` opens `aura-channel:` links. To-do rows (in the drawer, TASKS and the plan card) whose `moved_to()` is set are drawn muted, with `#slug` as a link.

## The desktop

- `shell/pointer/chat.rs::open_chat_menu`: when the hit block is a user block, call a new `tui.open_chat_message_menu(block, x, y, selected)` instead of the text menu.
- `chat/plan_card/mod.rs` and `chat/hits.rs`: add a `SpotKind::PlanTodo { index }` for each to-do row, placed before the card's `Plan` spot. A left click keeps opening the plan, and a right click calls `tui.open_plan_todo_menu(block, index, x, y)`.
- Queued rows and TASKS rows are grid rows, so they already work.

## Tests

- **aura-exec-tools:** the moved-out and added lines go through `apply_reports`, and an unknown id changes nothing.
- **aura-app** (`channels/tests/moves.rs`):
  - A queued message leaves the source queue, reaches the target coordinator, and the source chat gets `Moved` plus a stored note.
  - A to-do lands on the target list, and the source item is Cancelled with the marker.
  - A sent message is refused while its turn runs. After `Cancel`, it moves.
  - A running to-do is refused.
  - A rebuilt chat keeps the marker, in a `chat_notes` test.
- **aura-ui-terminal:**
  - The queued menu shows "Send to channel" with a submenu that lists the other channels in sidebar order.
  - Keyboard: Menu key, Down, Right, Down, Enter sends `SendToChannel`.
  - On a sent message: Stop while it runs, the move disabled with the hint, then enabled once it stops.
  - TASKS item and plan-card to-do menus.
  - The moved row renders greyed with its link, and a click opens the channel.
- **aura-desktop:** right-clicking a user block offers Stop and Send to channel, and right-clicking a plan-card to-do opens its menu.

## Docs, changelog and checks

- Add a "Send to channel" section to `docs/todo-and-queue-edits.md`. It records COO2's three decisions: a move is not a copy, a running item can't move until it is stopped, and the submenu lists every other channel in sidebar order.
- Write `changelog.d/right-click-send-message-task-to-another-rus535.md`.
- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, the file-size check, and the tests of aura-ui, aura-exec-tools, aura-app, aura-ui-terminal and aura-desktop. Then ship with `git_ship`.

## What could go wrong

- RUS531's zui menu migration and RUS527's plan-card restyle touch the same files. The hooks stay small so that rebasing on their work is a matter of resolving conflicts.
- `event.rs` and `context_menu/mod.rs` sit close to the 500-line limit. The file-size check catches it if they go over.
- A sent message's UI time and its record time differ. Notes therefore match on text plus the closest time, not on the exact time.
