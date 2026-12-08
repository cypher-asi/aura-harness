# Editing to-dos and queued messages by hand

A right click on a to-do in the drawer under the chat, or on a message in
the queued-messages panel, opens the shared context menu with **Edit** and
**Delete**. A **Copy** item comes first while text is selected. This works
the same in the terminal UI and the desktop app. The desktop draws both
lists on the terminal grid, so a right click reaches the same menu
(`aura-ui-terminal/src/app/context_menu/dock.rs`).

Labels have no trailing "…", following the rule for every menu, and the
shared menu component sizes the menu.

## Queued messages

These are the messages and commands that wait for an agent's turn to end.

| Item | What it does | Path |
| --- | --- | --- |
| Edit | Loads the message into the input, the same as its `✎` button. Only typed messages have it. | `UiEvent::EditQueued` |
| Delete | Asks `y`, then takes the entry out of the queue so it is never delivered. | `UiEvent::RemoveQueued` |

If the message already started, either because it was delivered into the
running turn or because it began its own turn, nothing changes and the
user sees a warning:

- Removing it says "That message already started; it can't be removed now".
- Editing it says "That message already started; your edit wasn't applied".

The handling is in `aura-app/src/event_loop/ui_events/queue.rs`.

## To-dos

A to-do shown in the UI carries its id on the agent's list
(`TodoView::id`). Items with no id, such as a plan's steps or a merge,
keep the plain text menu.

| Item | What it does |
| --- | --- |
| Edit | Opens EDIT TO-DO on the item's text and saves it with Save. |
| Delete | Immediately takes the item off the list. |

Either change shows in the drawer at once and goes to the session as
`UiEvent::EditTodo`. The session turns it into a note for the agent whose
last line applies the change. The note is either
`<todo_deleted todo_id="3"/>` or
`<todo_edited todo_id="3" content="…"/>`
(`aura-exec-tools/src/todo/by_user.rs`). The agent loop reads these lines
the same way it reads task reports (`apply_reports`), so the running loop,
a list rebuilt from the conversation and a checkpoint all agree.

How the note is delivered depends on the agent's state
(`aura-app/src/event_loop/ui_events/todos.rs`):

- **At rest here:** the list changes at once and the note joins the
  agent's conversation. The plan file it is building, its task, its path
  claims and its checkpoint are all updated, and the coordinator's and the
  channel's views get the new list. If the deletion cannot be checkpointed,
  the session keeps the original list, restores the row, and shows a warning.
- **Working, here or in the cloud:** the note goes into the running turn,
  and the loop applies it before its next model call.
- **Anything else** (a cloud agent at rest, or a session not open here):
  the user is told the change can't be made now, and the drawer goes back
  to the list as it was.

The note is not written to the agent's record. If a session is restored
from the record alone, without its checkpoint, a change made at rest is
lost.

## Send to channel

Work sent to the wrong channel can be moved to another one. **Send to
channel ▸** is on the right-click menu of:

- A queued message, between Edit and Delete. In the terminal, the queue
  panel's keys reach it too: select the entry (Shift+Up), then the Menu
  key or Shift+F10 opens its menu. Down moves to **Send to channel**,
  Right opens the submenu, Up and Down pick a channel, and Enter sends it.
- A message the user sent, in the chat (the grid's and the desktop's).
- A to-do of a plan card in the chat, once the agent's list holds it
  (while the plan is built).
- A to-do or item row of the TASKS tab, when its agent's list is known.

The submenu lists every channel but the one the item is in, in the order
CHANNELS shows them. Archived channels are left out. Picking a channel
sends `UiEvent::SendToChannel` (`aura-ui/src/events/channel_move.rs`).
The session moves the item and marks it
(`aura-app/src/event_loop/channels/moves.rs`):

| Item | What happens |
| --- | --- |
| Queued message | It leaves the queue and is delivered to the channel's coordinator through the same routing as a typed message, mentions included. Its attachments go with it. |
| Sent message | It is delivered the same way. The source agent's conversation keeps it, with a note saying it was moved, so its next turn leaves it alone. Attachments stay behind. |
| To-do | It is cancelled on its list and its text ends ` (moved to #slug)` (`<todo_moved>`). Then it is added to the coordinator's list under the next free id (`<todo_added>`). |

A moved message keeps its row in the chat it left, greyed, with
`↪ moved to #slug` under it. The slug is a link that opens the channel.
A queued message the chat never showed gets a greyed row of its own. The
mark is kept in the chat notes (`aura-app/src/chat_notes/moved.rs`), so a
chat rebuilt after a restart still shows it. The notes find a sent message
by its text and the time closest to the one the chat showed, within 10
minutes.

Nothing running moves. While the agent holding a sent message or a to-do
is working, **Send to channel** shows disabled, reading "stop it first".
The same menu offers **Stop** on any sent message or to-do whose agent
is working. It sends `UiEvent::Cancel` for that agent alone, so the rest
of the channel goes on. The session checks again and refuses with a
warning:

- A queued message that started meanwhile: "That message already started;
  stop it, then move it".
- A sent message while its turn runs: "Stop the running turn first, then
  move the message".
- A to-do while its agent works: "Stop the agent's turn first, then move
  the to-do".

## Decisions

- **"Message queue" means the queued messages** waiting to be delivered
  to an agent, shown in the queued-messages panel under the chat. Two other
  things in the app are called a queue, and these menus leave both alone:
  - The **merge queue**, shown on a channel's QUEUE tab, which already has
    its own right-click menu (Run next, Cancel, Queue again).
  - A **write subtask that waits** for another agent's paths, shown as
    "Queued: …".
- **Only to-do menu deletion is immediate.** For a queued message, menu
  Delete asks for `y`; any other key cancels. Its `✕` button still removes
  the message immediately.
- **Send to channel moves, it doesn't copy.** The original row stays in
  the source, greyed and marked "moved to #channel" with a link to it, so
  nothing silently disappears. A moved to-do stays on its list, cancelled
  and marked.
- **Nothing running moves until it is stopped.** While the item runs, the
  menu item is disabled with the hint "stop it first". A sent message or
  a to-do counts as running while its agent works at all, not only while
  that item is the one being done. This keeps the check the same in the UI
  and the session, and a to-do never reaches the other channel while its
  own list is still being changed.
- **The submenu lists every other channel in the sidebar's order.**
  Archived channels are left out, and folds and the search don't hide
  any.
- **The submenu is the app's own context-menu submenu.** It is the one
  "Move to group" uses, drawn by the shared menu component, and needs no
  new primitive. It moves to zui along with every other menu.
