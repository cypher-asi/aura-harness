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
| Delete | Asks `y`, then takes the item off the list. |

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
  channel's views get the new list.
- **Working, here or in the cloud:** the note goes into the running turn,
  and the loop applies it before its next model call.
- **Anything else** (a cloud agent at rest, or a session not open here):
  the user is told the change can't be made now, and the drawer goes back
  to the list as it was.

The note is not written to the agent's record. If a session is restored
from the record alone, without its checkpoint, a change made at rest is
lost.

## Decisions

- **"Message queue" means the queued messages** waiting to be delivered
  to an agent, shown in the queued-messages panel under the chat. Two other
  things in the app are called a queue, and these menus leave both alone:
  - The **merge queue**, shown on a channel's QUEUE tab, which already has
    its own right-click menu (Run next, Cancel, Queue again).
  - A **write subtask that waits** for another agent's paths, shown as
    "Queued: …".
- **Delete asks for `y` first**, through the same notice that archiving a
  channel or removing a project uses. Any other key cancels it. The row's
  own `✕` button still removes a queued message at once, as it did before.
