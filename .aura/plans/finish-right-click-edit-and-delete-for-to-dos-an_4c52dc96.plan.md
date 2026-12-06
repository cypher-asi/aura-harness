---
name: Finish right-click edit and delete for to-dos and queued messages
overview: Finish the right-click Edit and Delete menus already on my queued branch so they meet the assignment. Delete asks for y the way other deletes do, a message that was already sent says so, both apps are tested, and a doc records what "message queue" means.
created_at: 2026-12-06T00:33:43Z
author: 838818f4ab5c19f784e27e1b19f6809ae0c917771e457487062eec4e31f67957
model: claude/claude-opus-5-5
machine: aura-rus510-8388
todos:
- id: confirm
  content: Delete asks y first for to-dos and queued messages (pending field, key handler, notice)
  status: pending
- id: gone
  content: Removing an already-started queued message warns; aura-app tests for edit and delete of a gone message
  status: pending
- id: tests
  content: Terminal and desktop tests for edit and delete with confirmation
  status: pending
- id: doc
  content: docs/todo-and-queue-edits.md with the Decisions section, and a changelog update
  status: pending
- id: ship
  content: fmt, clippy, tests, file-size check, git_ship
  status: pending
---

# Finish right-click edit and delete for to-dos and queued messages

Finish the right-click Edit and Delete menus already on my queued branch so they meet the assignment. Delete asks for y the way other deletes do, a message that was already sent says so, both apps are tested, and a doc records what "message queue" means.

## Todos

- [ ] Delete asks y first for to-dos and queued messages (pending field, key handler, notice)
- [ ] Removing an already-started queued message warns; aura-app tests for edit and delete of a gone message
- [ ] Terminal and desktop tests for edit and delete with confirmation
- [ ] docs/todo-and-queue-edits.md with the Decisions section, and a changelog update
- [ ] fmt, clippy, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## Where it stands

My branch `aura/right-click-to-edit-delete-to-dos-and-qu-rus510` is in the merge queue but not merged yet. It already adds:

- A right-click menu on to-dos in the drawer and on queued messages, with Edit and Delete.
- The EDIT TO-DO form, and the `UiEvent::EditTodo` event.
- Handling in the event loop: idle sessions, running turns and refusals.
- Tests in aura-exec-tools, aura-app and aura-ui-terminal.

I keep working on that branch, so the queue entry picks up the new commits.

I checked the desktop app. Its to-do drawer and queued-messages panel are rows of the terminal grid, so a right click reaches the same menu. A new desktop test (`pointer/tests/dock_row_menu.rs`) confirms Edit and Delete appear for both kinds of row.

## What is missing against the assignment

- **Confirmation.** Delete runs at once today. Elsewhere the app asks first ("Archive channel #x? Press y to confirm", with a `pending.*` field and a handler in `keys/normal.rs`). Both Deletes will follow that pattern: a new `pending.delete_dock_row`, a warning notice naming the item, then `y` deletes and any other key shows "Cancelled". The label stays "Delete", with no "…", per RUS511's rule on main.
- **Already delivered.** If a queued message has already started, editing it warns ("That message already started; your edit wasn't applied"), but removing it only writes a debug log. `ui_events/queue.rs::remove` will warn "That message already started; it can't be removed now" and send the queue again. Tests cover edit and delete of a message that has already gone.
- **Desktop tests.** Extend the desktop test so it deletes a to-do and a queued message (with the confirmation) and edits both.
- **Doc.** A new `docs/todo-and-queue-edits.md` explains what the menus do and the paths they use. Its Decisions section says that "message queue" means the queued messages waiting for an agent, and not the merge queue (the channel QUEUE tab, which has its own right-click menu).

## Decisions

- "Message queue" means the queued messages waiting for an agent, as COO2 decided.
- Delete asks for `y` through the notification pattern, the same as archiving a channel or removing a project.
