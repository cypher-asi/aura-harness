---
name: Standard create modal for every + button
overview: Add a form modal to zui-kit and route every search-row + (Channels, Projects, Agents, Workflows, Vault) and the existing channel form (create and edit) through it. The terminal paints it through the zui cell bridge, so the desktop shows it too.
created_at: 2026-12-05T21:59:12Z
author: e038221c0ab21acdcc9f9b8867022332e07d2ce4a0559fde97ace325fa60403b
model: claude/claude-opus-5-5
machine: aura-rus496-e038
todos:
- id: kit-modal
  content: Add zui-kit modal component (logic, view, style, unit tests, tests/it/modal.rs, RULES, design doc, zui changelog)
  status: pending
- id: host
  content: 'Add app/form_modal host: OpenForm, CreateForm trait, key bridge, Dialog::Form, FieldId::Form'
  status: pending
- id: render
  content: Add renderer/modals/form.rs painting the modal body via zui_look cells inside the ratatui frame
  status: pending
- id: channel
  content: Move the channel form (create and edit) onto the host; delete renderer/modals/channel_form.rs; update its tests
  status: pending
- id: projects
  content: Projects + opens NEW PROJECT (Folder, Browse folders) sending CreateProject
  status: pending
- id: agents
  content: Agents + opens NEW AGENT; add UiEvent::CreateDefinition and its aura-app handler
  status: pending
- id: workflows
  content: Workflows + opens NEW WORKFLOW sending WorkflowRequest::Create; drop Asking::NewName
  status: pending
- id: vault
  content: Vault + opens NEW SECRET (Kind, Name, Username, Value) sending VaultAction::Add; drop Add submenu
  status: pending
- id: tests
  content: 'App tests: modal confirm/cancel/validation/buttons and each section''s create flow'
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, tests (zui, ui crates, aura-app workflows), file-size check, changelogs, git_ship
  status: pending
---

# Standard create modal for every + button

Add a form modal to zui-kit and route every search-row + (Channels, Projects, Agents, Workflows, Vault) and the existing channel form (create and edit) through it. The terminal paints it through the zui cell bridge, so the desktop shows it too.

## Todos

- [ ] Add zui-kit modal component (logic, view, style, unit tests, tests/it/modal.rs, RULES, design doc, zui changelog)
- [ ] Add app/form_modal host: OpenForm, CreateForm trait, key bridge, Dialog::Form, FieldId::Form
- [ ] Add renderer/modals/form.rs painting the modal body via zui_look cells inside the ratatui frame
- [ ] Move the channel form (create and edit) onto the host; delete renderer/modals/channel_form.rs; update its tests
- [ ] Projects + opens NEW PROJECT (Folder, Browse folders) sending CreateProject
- [ ] Agents + opens NEW AGENT; add UiEvent::CreateDefinition and its aura-app handler
- [ ] Workflows + opens NEW WORKFLOW sending WorkflowRequest::Create; drop Asking::NewName
- [ ] Vault + opens NEW SECRET (Kind, Name, Username, Value) sending VaultAction::Add; drop Add submenu
- [ ] App tests: modal confirm/cancel/validation/buttons and each section's create flow
- [ ] fmt, clippy -D warnings, tests (zui, ui crates, aura-app workflows), file-size check, changelogs, git_ship

<!-- end of generated header: edit below -->

## What exists today

The agents panel draws a search row with a `+` on six tabs (`renderer/agents/*`, `search_row` in `renderer/agents/mod.rs`). Each `+` does something different:

| Tab | What `+` does now | Backend that creates |
|---|---|---|
| Channels | Opens the channel form dialog (`app/channel_form/`, `renderer/modals/channel_form.rs`) | `UiEvent::CreateChannel` |
| Projects | Opens the folder browser (`prompt_new_project`) | `UiEvent::CreateProject { folder, switch }` |
| Agents (roster) | Sends `EditDefinition(None)`: a skeleton `new-agent` opens in the editor | `AgentDefinitions::create(Option<&str>)` |
| Workflows | Asks "New workflow name:" on the input line | `WorkflowRequest::Create { name }` |
| Vault | Opens a kind submenu, then three input-line questions | `VaultAction::Add { name, kind, username, secret }` |
| Bench | Opens the BENCH setup form in the chat panel | `BenchRequest` |

Archive and Integrations have no `+`. Every dialog draws through the ratatui `Modal` frame in `aura-ui-widgets/src/components/modal/`. zui-kit on main has no modal or dialog, and nothing in the app paints through zui yet. The bridge exists, though: `aura_ui_widgets::zui_look::{theme, cells::paint}` paints a zui display list into a ratatui buffer, and its tests already render a kit `Button` that way.

## Phase 1: the zui-kit modal component

A new `repos/zui/crates/zui-kit/src/components/modal/` folder, laid out like the other kit components (`mod.rs` logic, `view.rs`, `style.rs`, `tests.rs`), exported from `components/mod.rs` and added to `RULES`.

The modal owns the dialog's structure: title, field rows, error and detail lines, Cancel and Confirm buttons, the focus order, the keys and validation. **The text of a field belongs to its owner**, so the app keeps its own line editing for these fields: word moves, mouse selection, and the Cut/Copy/Paste menu that every app field shares through `FieldId`. The owner passes each field's text to the modal as a `TextInputState` (text, caret, anchor) only for the view.

```rust
pub enum FieldKind { Text, Secret, Choice, Action }
pub struct ModalField { pub key: Key, pub label: String, pub kind: FieldKind,
    pub value: TextInputState, pub placeholder: String, pub detail: Option<String>,
    pub error: Option<String>, pub required: bool, pub disabled: bool }
pub struct ModalProps { pub key: Key, pub title: String, pub fields: Vec<ModalField>,
    pub confirm: String, pub cancel: String, pub status: Option<String> }
pub enum ModalFocus { Field(usize), Cancel, Confirm }
pub struct ModalState { pub focus: ModalFocus, pub attempted: bool, /* button interactions */ }
pub enum ModalMessage { Confirm, Cancel, Focused(ModalFocus), Cycle { field: usize, forward: bool }, Action(usize) }
```

These are the behaviours every dialog gets from it:

- **Esc** cancels. **Ctrl+Enter** confirms from anywhere. **Enter** goes to the next field. On the last field or the Confirm button it confirms; on Cancel it cancels; on an `Action` field it activates the action.
- **Tab, Down, Shift+Tab and Up** move focus in this order: the fields, then Cancel, then Confirm. Focus wraps at the ends and skips disabled fields. Left and Right move between the two buttons. On a `Choice` field, Left and Right (or Space) cycle the value.
- **Pointer.** A press on a field row focuses it, and a release on a button cancels or confirms (`Interaction` at `cx.child(key)`).
- **Validation.** When a confirm is attempted while a required field is empty or any field has an `error`, the modal sends no `Confirm`. It sets `attempted`, focuses the first bad field and returns `Focused`, and the view shows "Required" or that field's error under it. The owner sets `error` for its own rules, such as the slug format.
- Any other key or text event returns `None`, and the owner edits the focused text field with it.
- **View.** `Modal::view` is a `modal` card holding the title and then `Modal::body`. Hosts that draw the title on a frame of their own call `body` directly, and the terminal does this. Each field has a `›` marker and an accented label while focused, its value (text with a lit `modal-caret` cell, `•` for secrets, `‹ value ›` for choices), and then its detail and error lines. A status line follows, then a `modal-buttons` row aligned to the end with a kit `Button` for Cancel and one with the `primary` variant for Confirm.
- **Style.** All rules use tokens only: the surface fill, the accent for focus and the primary button, `COLOR_ERROR` for errors, and muted text for details. `Theme::check` must stay clean.
- **Tests.** Unit tests in `modal/tests.rs`, as the kit does for each component, cover confirm, cancel, focus order and wrapping, choice cycling, required and error validation, and button presses. A `tests/it/modal.rs` test renders the default theme with `MonoMeasure` and checks the keys and that the theme check is clean.
- Update `repos/zui/docs/design.md`: add `modal` to the kit's component list and note under batch 8 that the modal and the channel form have moved. Add a zui `changelog.d` fragment.

## Phase 2: one host in the terminal app

A new `aura-ui-terminal/src/app/form_modal/` module is the only place that opens, drives and closes a create or edit dialog.

- **State.** An `OpenForm` holds the `zui_kit::ModalState`, the app-side text of each field (`FieldText`: text, byte cursor, `LineSelection`, the same struct the channel form uses now), and a `FormKind` enum. Its variants are `Channel(ChannelForm)`, `Project(ProjectForm)`, `Agent`, `Workflow` and `Secret(SecretForm)`.
- **Forms.** A small trait, `CreateForm`, is shared by the five forms. It has `props` (the `ModalProps`), `cycle` (choices), `action` (Action fields), `validate` (per-field errors) and `submit` (the `UiEvent` to send).
- **Dialogs.** `Dialog::ChannelForm` becomes `Dialog::Form`, and `FieldId::ChannelForm(ChannelField)` becomes `FieldId::Form(usize)`. Pastes, the text context menu and pointer selection then work for every form's text fields with no extra code. The places to change are `app/modal.rs`, `keys/mod.rs`, `line_field/*`, `context_menu/text.rs` and `images/mod.rs`.
- **Keys.** `form_modal/keys.rs` turns crossterm `KeyEvent`s into `zui::Event`s and feeds them to `Modal::update`. Whatever the modal leaves goes to `edit_line` on the focused text field. Slug fields lowercase what is typed. A form may intercept a key before the modal; the channel form does this so Enter on "New project" still opens the folder browser.
- **Rendering.** A new `renderer/modals/form.rs` replaces `channel_form.rs`. The ratatui `Modal` keeps drawing the backdrop, border, title and close button, and the form's status or notice goes in its status line. For the body, the renderer builds `Modal::body` and lays it out with `zui::render` at the body's width and `MonoMeasure::CELLS`. It reserves that many rows and paints the display list into the body rect with `zui_look::cells::paint` and the `zui_look::theme` of the app theme. From the frame's bounds it records the text fields' `FieldCells` and the button rects for the pointer. Long text is windowed to the caret as `line_view::window` does now.

## Phase 3: every + through the modal

- **Channels.** The channel form moves onto the host for both create and edit. Its fields are Slug (text; read-only when editing), Title, Description, Project (a choice with the folder under it; "New project" + Enter opens the browser) and Agents run (a choice with its detail line). The behaviour in the module docs of `channel_form/mod.rs` stays the same, and `renderer/modals/channel_form.rs` is deleted.
- **Projects.** `+` opens NEW PROJECT. Folder is a required text field that starts at the launch directory, and "Browse folders…" is an Action field that opens the folder browser over the form; the folder picked fills the Folder field. Confirm checks that the path is an existing directory (error "Not a folder") and sends `CreateProject { folder, switch: true }`. Changes go in `app/apps/projects/folders.rs`.
- **Agents.** `+` opens NEW AGENT with a required Name field, checked as `validate_name` does it (lowercase letters, digits, `-` and `_`, not starting with `-` or `_`). A new `UiEvent::CreateDefinition(String)` goes in `aura-ui/src/events/event.rs`. `aura-app`'s roster handler calls `definitions.create(Some(&name))` and opens the editor, as `handle_edit_definition` does for `None`. This is the existing store, newly reached through one event variant.
- **Workflows.** `+` opens NEW WORKFLOW with a required Name field and sends `WorkflowRequest::Create { name }`. Rename, delete and node settings stay on the input line, and `Asking::NewName` goes.
- **Vault.** `+` opens NEW SECRET. Its fields are Kind (a choice over `VaultKind::ALL`), Name (required, `a-z 0-9 . _ -`), Username (shown only for a login) and Value (a required secret field). It sends `VaultAction::Add`. The Add submenu and the `AddName`, `AddUsername` and `AddSecret` questions go; rotation stays on the input line.

## Decisions

- **Bench is not moved in this change.** Its `+` opens a run setup in the chat panel rather than a create dialog: twelve rows, model pickers opened over it, and a cost estimate before Start. Rebuilding it as a modal is its own task. The report says so, so COO2 can assign it.
- **Archive and Integrations get no `+`.** Nothing in either is created from the UI: archived agents come from archiving, and integrations are connected through the vault and settings.
- **The folder browser stays a dialog of its own.** It is a browser, not a create form; NEW PROJECT and the channel form open it.
- The modal keeps the ratatui frame for the border and the title, because the cell painter draws no borders. The body is zui's, so batch 8 only has to swap the frame.
- RUS494, who owns the zui migration (batch 8 covers Modal and the channel form), was messaged before building. If it is working in these files, the build rebases onto its branch rather than rewriting the same dialog.

## Tests and checks

- zui: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` in `repos/zui`.
- Harness: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal -p aura-ui-widgets -p aura-ui`, and the workflow end-to-end test in `aura-app` (`event_loop::tests::workflows::list`). That test presses the `+` and types a name, so it now exercises the modal all the way to the store.
- App tests for the modal through the app: Enter confirms, Esc and a press off the box cancel, a required field blocks and focuses, and a click on Cancel or Confirm works. Every section gets a create-flow test (channel, project, agent, workflow, secret), each asserting the event it sends.
- Existing channel form, field pointer, channel menu, modal and renderer tests are updated to the new dialog and field ids, keeping what they assert about behaviour.
- `bash scripts/check_file_size.sh`: no file over 500 lines and no function over 50.
- Changelog fragments go in `repos/aura-harness/changelog.d/` and `repos/zui/changelog.d/`, named after the branch.

## What could go wrong

- The cell painter has not drawn a whole form before. The renderer tests check the body's lines (labels, `›` marker, the caret cell, buttons), so any gap in layout or painting shows up there and gets fixed in the bridge.
- Renaming `Dialog::ChannelForm` and `FieldId::ChannelForm` touches about 25 files. The compiler finds them all, and the work is done before the per-section forms so they don't conflict.
