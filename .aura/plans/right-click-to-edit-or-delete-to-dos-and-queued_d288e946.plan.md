---
name: Right-click to edit or delete to-dos and queued messages
overview: A right click on a to-do in the to-do drawer or on an entry of the queued-messages panel opens the shared context menu with Edit and Delete (and Copy when text is selected). To-do edits reach the agent as report-style lines, so the live list, the agent loop and a list rebuilt from history all agree.
created_at: 2026-12-06T00:03:07Z
author: 838818f4ab5c19f784e27e1b19f6809ae0c917771e457487062eec4e31f67957
model: claude/claude-opus-5-5
machine: aura-rus510-8388
todos:
- id: lines
  content: Add todo_deleted/todo_edited lines, apply/parse fns and note builder in aura-exec-tools todo/by_user.rs; hook into apply_reports; tests
  status: pending
- id: types
  content: Add TodoView.id + own_content, UiEvent::EditTodo with TodoEdit/TodoChange (event.rs kept at 500 lines)
  status: pending
- id: literals
  content: 'Fill id in todo_views and plan step views; add id: None to every other TodoView literal across crates'
  status: pending
- id: loop
  content: 'Event loop: Domain::Todos + ui_events/todos.rs (idle apply + checkpoint, steer mid-turn, warn otherwise); tests'
  status: pending
- id: menu
  content: 'UI: dock.rs menu target, right_click hook, TodoHit::Item{id}, todo_hit_at, queue_spot_at visibility, run items'
  status: pending
- id: form
  content: 'UI: TodoForm (EDIT TO-DO, Save) in form_modal, early hud update for edit and delete; tests in app/tests/dock_row_menu.rs'
  status: pending
- id: ship
  content: Changelog entry, fmt, clippy, tests, file-size check, git_ship
  status: pending
---

# Right-click to edit or delete to-dos and queued messages

A right click on a to-do in the to-do drawer or on an entry of the queued-messages panel opens the shared context menu with Edit and Delete (and Copy when text is selected). To-do edits reach the agent as report-style lines, so the live list, the agent loop and a list rebuilt from history all agree.

## Todos

- [ ] Add todo_deleted/todo_edited lines, apply/parse fns and note builder in aura-exec-tools todo/by_user.rs; hook into apply_reports; tests
- [ ] Add TodoView.id + own_content, UiEvent::EditTodo with TodoEdit/TodoChange (event.rs kept at 500 lines)
- [ ] Fill id in todo_views and plan step views; add id: None to every other TodoView literal across crates
- [ ] Event loop: Domain::Todos + ui_events/todos.rs (idle apply + checkpoint, steer mid-turn, warn otherwise); tests
- [ ] UI: dock.rs menu target, right_click hook, TodoHit::Item{id}, todo_hit_at, queue_spot_at visibility, run items
- [ ] UI: TodoForm (EDIT TO-DO, Save) in form_modal, early hud update for edit and delete; tests in app/tests/dock_row_menu.rs
- [ ] Changelog entry, fmt, clippy, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## How it works today

The queued-messages panel (`renderer/queue_panel`, `app/queue_panel`) already has `✎` and `✕` buttons that call `start_queue_edit` and `remove_queued`, which send `UiEvent::EditQueued` and `UiEvent::RemoveQueued`. A right click on any row docked under the chat (queue or to-do drawer) only opens the chat's text menu with Copy (`right_click` in `app/context_menu/text.rs`).

To-dos belong to the agent: the agent loop owns the list while a turn runs (`LoopState::result.todos`), the idle `AgentSession::todos` holds it between turns, and `todos_from_history` rebuilds it from the conversation. Lines in user-role messages already move to-dos on from outside `todo_write` (`apply_reports` in `aura-exec-tools/src/todo/reports.rs`: `<task_report …/>`, `<task_cancelled …/>`), applied live by `observe_task_reports`, at replay by `todos_from_history`, and on cloud turns by the same loop. The UI's `TodoView` has no id, so nothing in the UI can name a to-do today.

## Design

**To-do changes are lines, like reports.** Two new lines in a new module `aura-exec-tools/src/todo/by_user.rs`: `<todo_deleted todo_id="3"/>` removes the item, and `<todo_edited todo_id="3" content="New text"/>` rewords it (content with `&`, `"` escaped as `&amp;`, `&quot;` and line breaks folded to spaces). `apply_reports` gains both branches, so the running loop, history replay and checkpoints all get them with no other loop change. A helper builds the note the agent reads: one plain sentence ("The user deleted to-do 3 from your list by hand.") followed by the line.

**The UI names a to-do by its id.** `TodoView` gets `id: Option<String>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`), filled by `todo_views` and the plan step views; `None` where no id is known, and such items get no Edit or Delete. `TodoView::own_content()` returns the text without the `(needs you: …)` suffix, for the edit field.

**One event.** `UiEvent::EditTodo(TodoEdit)` with `TodoEdit { agent_id, todo_id, change: TodoChange }` and `TodoChange::{Content(String), Delete}`, defined in a new `aura-ui/src/events/todo_edit.rs`. `events/event.rs` is at exactly 500 lines, so the variant goes in compactly and two blank separator lines between the channel variants are dropped to stay at the limit.

**Event loop.** A new `ui_events/todos.rs` handles it, routed by a new `Domain::Todos` in `domain_of`:

- Idle session (`state.idle.get_mut`): apply the note with `apply_reports`; on a change set `session.todos`, push `Message::user` with `HARNESS_LABEL` plus the note onto `session.messages` (sanitize merges it into the next prompt), mirror into the plan file with `sync_todo_list` when `building_plan`, call `hub.note_todos` and `session.tasks.set_items` as `on_progress` does, send `SetTodos`, and `save_checkpoint`. No change (unknown id, same text): resend `SetTodos` so the UI's early update is undone.
- Running turn, local or cloud: `delivery::steer(state, agent_id, SteerSource::Harness, &note)`; the loop applies it via `observe_task_reports` and emits the list.
- Neither (an idle cloud agent, an unopened session): `ShowWarning` that its to-dos can be changed once it is open or working, then `hud::send_session_of` to put the UI's list back.

The note is not recorded in the kernel record; a list restored from the record alone (no checkpoint) loses an idle edit. That is stated in the module doc.

**Menus.** A new `app/context_menu/dock.rs` adds `DockRow::{Todo { id }, Queued(u64)}` and `MenuTarget::Dock { row, copy: Option<ChatCopy> }`. In `right_click`, after the input-box check and before the chat text menu, `open_dock_row_menu` looks for a queue entry (`queue_spot_at`, made `pub(in crate::app)`) or a to-do item hit (new `todo_hit_at` in `todo_drawer/press.rs`) under the pointer. Items: Copy first when a docked selection exists (keeps the existing "right click on the drawer offers Copy" behavior), then Edit (to-dos with an id, editable queue messages), then Delete. Merges and the drawer's other rows still get the text menu.

Labels are plain "Edit" and "Delete", with no trailing "…", per COO2's heads-up: `dock::label` is consulted at the top of `menu_label`, away from the lines the menu-widening member is changing, and nothing sets a width; the shared `components::menu` sizes it.

Running items, from `run_context_menu_item`:

- Copy runs the text menu's chat copy (`run_text_item` with `TextTarget::Chat(copy)`).
- Queue Edit calls `start_queue_edit`, and Delete calls `remove_queued`, the same as the row buttons.
- To-do Delete removes the item from `hud.todos` at once and sends `EditTodo` with `TodoChange::Delete`.
- To-do Edit opens a form dialog, `FormKind::Todo(TodoForm)` in a new `app/form_modal/todo.rs`. It is titled EDIT TO-DO, has one required field filled with `own_content()` and confirms with "Save". Its event updates `hud.todos` early through a small hook in `form_outcome`.

`TodoHit::Item` becomes `Item { id, assignee }` with a `TodoHit::item(&TodoView)` constructor, so the renderer's line in `renderer/todo_drawer/mod.rs` (497 lines) stays one line; `commands/hud.rs::cmd_set_todos` becomes `pub(in crate::app)` for the early update.

## What could go wrong

- About 89 `TodoView { … }` literals in 49 files (mostly tests, also `aura-desktop` snapshots) need `id: None`; patterns that destructure `TodoView` must not gain `id: None`.
- A steered note that arrives as a turn ends runs as a harness turn of its own (existing `Steering::finish` behavior); the agent then just reads the change.
- Two to-dos with the same text are no problem, since everything goes by id.
- File limits: `context_menu/mod.rs` (466), `todo_drawer/mod.rs` (484) and `renderer/todo_drawer/mod.rs` (497) take only a few lines each; new logic lives in new files.

## Tests

- `aura-exec-tools` (`todo/by_user` tests): line round-trip with quotes, ampersands and newlines; edit and delete through `apply_reports`; unknown id and unchanged text give `None`.
- `aura-app` (`event_loop/tests/todo_edits.rs`): an idle delete removes the item, appends the harness note and sends `SetTodos` without it; an edit rewords it; `todos_from_history` over the new messages rebuilds the same list.
- `aura-ui`: `own_content` strips the needs-you suffix.
- `aura-ui-terminal` (`app/tests/dock_row_menu.rs`): right-clicking a to-do offers exactly Edit and Delete, labeled without "…"; Delete sends `EditTodo` and drops the row; Edit opens EDIT TO-DO prefilled and Save sends `Content`; a queued message offers Edit and Delete and runs `RemoveQueued` and the queue edit; a non-editable entry offers only Delete; the existing drawer Copy test still passes.

Checks: `cargo test -p aura-exec-tools -p aura-ui -p aura-app -p aura-ui-terminal -p aura-desktop`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `bash scripts/check_file_size.sh`, run from `repos/aura-harness`. Changelog entry in `repos/aura-harness/changelog.d/<branch>.md`.
