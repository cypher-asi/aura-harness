---
name: 'Integrations page: edit details in the middle panel'
overview: 'Clicking an integration in the Integrations list opens its details in the middle panel as an in-place form: read-only facts, editable settings, a masked key field, and Save and Cancel. It is built on a new zui-kit FormPanel component. The terminal UI draws it, and the desktop app shows it through the same grid. Saves go through a new IntegrationAction::Save that persists the settings and the key.'
created_at: 2026-12-06T02:08:37Z
author: f8c604e479b6dd73c7a1561b7e31c49cf310e717809ce5cf663f2675525d0b2f
model: claude/claude-opus-5-5
machine: aura-rus538-f8c6
todos:
- id: coordinate
  content: Get RUS531's answer on the zui-kit modal, components/mod.rs and form host files; adapt if it is editing them
  status: pending
- id: zui-form-panel
  content: Add zui-kit FormPanel (facts, modal field rows, status, Save/Cancel disabled until changed) with tests and zui changelog
  status: pending
- id: ui-events
  content: 'aura-ui: add IntegrationAction::Save with secret-hiding Debug and IntegrationFieldKind with reject, plus unit tests'
  status: pending
- id: app-save
  content: 'aura-app: map field kinds into the view, handle Save (configure then connect), test persistence and reject parity'
  status: pending
- id: form-host
  content: 'aura-ui-terminal: add FormPlace on OpenForm, FieldId::Page, CreateForm::is_secret copy guard, shared renderer/zui_form.rs'
  status: pending
- id: page-app
  content: Split apps/integrations into a folder; add the page state, IntegrationForm, selection on click, keys, pointer, save/cancel/note handling and empty states
  status: pending
- id: page-render
  content: Add renderer/integration_page.rs (titled panel plus FormPanel, focus kept in view) and hook it into render_content_panels
  status: pending
- id: tui-tests
  content: Add terminal app tests for selection, edit, save, cancel, validation, secrets and empty states, and tests/it/integration_page.rs
  status: pending
- id: desktop-test
  content: 'Add the desktop snapshot test integration_page.rs: click, page shown, type, save event, same_both_ways'
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, the tests and check_file_size.sh in both projects, write the harness changelog, then git_ship
  status: pending
---

# Integrations page: edit details in the middle panel

Clicking an integration in the Integrations list opens its details in the middle panel as an in-place form: read-only facts, editable settings, a masked key field, and Save and Cancel. It is built on a new zui-kit FormPanel component. The terminal UI draws it, and the desktop app shows it through the same grid. Saves go through a new IntegrationAction::Save that persists the settings and the key.

## Todos

- [ ] Get RUS531's answer on the zui-kit modal, components/mod.rs and form host files; adapt if it is editing them
- [ ] Add zui-kit FormPanel (facts, modal field rows, status, Save/Cancel disabled until changed) with tests and zui changelog
- [ ] aura-ui: add IntegrationAction::Save with secret-hiding Debug and IntegrationFieldKind with reject, plus unit tests
- [ ] aura-app: map field kinds into the view, handle Save (configure then connect), test persistence and reject parity
- [ ] aura-ui-terminal: add FormPlace on OpenForm, FieldId::Page, CreateForm::is_secret copy guard, shared renderer/zui_form.rs
- [ ] Split apps/integrations into a folder; add the page state, IntegrationForm, selection on click, keys, pointer, save/cancel/note handling and empty states
- [ ] Add renderer/integration_page.rs (titled panel plus FormPanel, focus kept in view) and hook it into render_content_panels
- [ ] Add terminal app tests for selection, edit, save, cancel, validation, secrets and empty states, and tests/it/integration_page.rs
- [ ] Add the desktop snapshot test integration_page.rs: click, page shown, type, save event, same_both_ways
- [ ] Run fmt, clippy -D warnings, the tests and check_file_size.sh in both projects, write the harness changelog, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The Integrations page is the INTEGRATIONS tab of Home's left panel (`AgentsTab::Integrations`). The list is drawn in `aura-ui-terminal/src/renderer/agents/integrations.rs` and run by `src/app/apps/integrations.rs` (408 lines). A left or right click on a row opens its context menu (Connect, Settings › field, Test, Disconnect). Connect and Settings then ask for a value one line at a time in the chat input (`AppState::IntegrationInput`). The middle panel only shows the empty message "Pick an integration on the left…" (`apps/empty.rs`, `app_empty()` is always true for Integrations).

The desktop app (`aura-desktop`) draws this same terminal UI into its window grid. Its lists paint natively from the same `ListView`, and zui bodies are painted into cells, so a page drawn in the terminal renderer also shows up on the desktop. Nothing needs to be built twice. The desktop only needs its own UI test.

Settings and Profile (`app/shell`, `renderer/shell`) work like this: a list of areas on the left and the picked area's page in one main panel (`titled_panel`). Pages are `PageRow`s drawn as shared list rows. Esc on a page goes back to the list. Their controls act at once and hold no typed text, so they have no Save, Cancel or validation of their own. The standard place for those is zui-kit's `Modal` (`repos/zui/crates/zui-kit/src/components/modal`). It has text, secret, choice and action field rows, `Required` and error lines under a field, and Cancel and Confirm. The app hosts it in `app/form_modal` (`OpenForm`, `CreateForm`, `FieldId::Form`) and `renderer/modals/form.rs`.

Saving needs no new storage. `Registry::configure` writes `config.json`, and `Registry::connect` / `connect_login` seal the key (`aura-app/src/integrations/ui.rs`). The UI never receives a stored key. `IntegrationView.stored` only says whether one exists.

## What the user gets

- **Selection.** A left click on an integration selects it (lit like the open channel) and shows its page in the middle panel. The page runs from the top of the chat column to the footer, with no input, like a Settings page. A right click still opens the row's menu, which is unchanged.
- **The page.** It is titled with the integration's name. Read-only facts come first: status (with its dot tone), description, what it provides, how to sign in (the CLI login command), access, tools, and "Key: stored / not stored". Then the editable fields: one per setting (text, or a choice for bool and choice settings), the key as a secret field (or a username and a secret password for a login integration), then the action rows "Test connection" and "Disconnect" (disabled with no stored key). Save and Cancel come last.
- **Secrets.** The key field is always empty and masked. Its placeholder says "stored · type a new key to replace it" or "not set". Typed characters show as dots. A secret field can't be copied or cut, and it goes only into the Save action, whose `Debug` hides it.
- **Saving.** Save is disabled until something changed. Save sends one `IntegrationAction::Save` and shows "Saving…" on the form's status line. When the list comes back with that action's note: on success the form reloads clean from the new values, and the usual "GitHub: saved" notice shows. On failure the edits stay and the error shows on the status line, with the notice too.
- **Cancelling.** Cancel, or Esc while changed, puts the stored values back. Esc with nothing changed closes the page, so nothing is selected and the empty state shows.
- **Validation.** Before sending, each setting is checked against its kind (URL, number with bounds, whole number, bool, choice). A login needs both its username and its password. Problems show under the field, the modal's way, and block Save. The engine still checks too, and anything it refuses shows on the status line.
- **Empty states.** With nothing selected: "Pick an integration on the left to see and edit its details." With none listed: "No integrations." While loading: "Loading…". The list already says the last two, and the middle panel now says them as well.
- **Keys.** While the page is shown it takes the keys, like the modal: Tab, Up and Down move between fields; Left and Right cycle a choice; Enter moves on or saves; Ctrl+Enter saves. The shell's Alt+Shift shortcuts and an open menu still come first.

## New zui-kit component: FormPanel

`repos/zui/crates/zui-kit/src/components/form_panel/` (`mod.rs`, `view.rs`, `style.rs`, `tests.rs`) is an in-place form drawn inside a panel instead of a modal card. It is built on the modal, so both behave the same:

```rust
pub struct FormPanelProps {
    pub form: ModalProps,    // key, fields, confirm ("Save"), cancel, status
    pub facts: Vec<Fact>,    // read-only label/value rows above the fields
    pub changed: bool,       // Save and Cancel work only once something changed
}
pub struct Fact { pub label: String, pub value: String, pub tone: FactTone }
pub enum FactTone { Plain, Muted, Success, Error }
// Component: State = ModalState, Message = ModalMessage
```

- `update` disables both buttons' `Interaction` while `!changed`, delegates to the modal's keys and pointer, and drops a `Confirm` while unchanged.
- `view` is a `form-panel` column: `form-fact` rows, then the modal's field rows, the status line, a gap, and its own button row with `disabled: !changed`. It uses the modal's keys (`field_key`, `value_key`, `cancel_key`…) so a host's hit-testing is the same.
- In the modal, only `view::field_row` and `keys::{on_key, on_pointer}` become `pub(crate)`. Modal behaviour does not change. `components/mod.rs` gets the `mod`, the `pub use` and the `RULES` entry.
- Tests sit in the kit's per-component `tests.rs`: facts render, buttons are disabled until changed, Confirm is refused while unchanged, validation focuses the first bad field, Escape cancels.

Settings and Profile do not adopt it now (see Decisions).

## Event model and saving (aura-ui, aura-app)

In `aura-ui/src/events/views/integrations.rs` (split into `integrations/{mod.rs, field_kind.rs}` if it grows):

- Add `IntegrationAction::Save(IntegrationChanges)` with `IntegrationChanges { config: Vec<IntegrationFieldValue { key, value }>, credentials: Option<IntegrationCredentials> }` and `IntegrationCredentials::{Key { secret }, Login { username, password }}`. `Debug` prints the changed keys only and `credentials: …`. Serde stays tagged like the rest.
- Add `IntegrationFieldKind { Text, Url, Bool, Choice { choices }, Number { min, max, integer } }` as `#[serde(default)] kind` on `IntegrationFieldView`. It gets a `reject(&self, value) -> Option<String>` that mirrors the engine's `FieldKind::reject`, with the same messages.

In `aura-app/src/integrations/ui.rs`:

- `view()` maps the manifest's `FieldKind` into the view's `kind`.
- `Integrations::run` handles `Save`: it configures each changed setting in order, then connects with the credentials, and stops at the first error. The note says "saved", or "saved; connected: …", or the error. Logging stays `integration`/`ok` only.
- Tests go in `src/integrations/tests.rs`, next to the existing action tests:
  - A save persists. It uses a registry `with_settings_file` on a tempdir, and a fresh registry reads the values back.
  - A save with a key stores it.
  - A bad value saves nothing after it and reports the error.
  - A table checks that the view's `reject` matches the engine's.

## Hosting the form in the page (aura-ui-terminal)

The dialog host is reused rather than copied:

- `OpenForm` gets a `place: FormPlace { Dialog, Page { changed } }`. Its `feed` calls `FormPanel::update` for a page and `Modal::update` for a dialog. `FormKind` gets `Integration(Box<IntegrationForm>)`. The dialog path is unchanged.
- `line_field::FieldId` gets `Page(usize)`. `line_field_parts`, `focus_field`, `focused_field` and `field_changed` route it to the page's form, so pointer selection, the text menu and pastes work as in the dialog (paste through `images/mod.rs`).
- `CreateForm` gets `is_secret(field)` (from its field's kind). `field_selected_text` returns nothing for a secret field in the dialog or the page, so neither copy nor cut can take it.
- The zui-body helpers in `renderer/modals/form.rs` (`lay_out`, `text_room`, `field_cells`, `paint_body`, `cells`) move to a shared `renderer/zui_form.rs`, parameterised by the `FieldId` to record. The dialog and the page both use it.

`src/app/apps/integrations.rs` becomes a folder to stay under 500 lines:

- `integrations/mod.rs`: list state, rows, notes and menu actions, as today.
- `integrations/input.rs`: the input-line asks (`Asking`, prompts, masking), moved as is.
- `integrations/page/mod.rs`: `IntegrationPage { id, form: OpenForm, saving: bool }`, select and close, `integration_draws_center()`, and reloading from a new list. A clean form reloads its values; an edited one keeps them and refreshes only its facts. A selected integration that drops out of the list closes the page.
- `integrations/page/form.rs`: `IntegrationForm` implements `CreateForm`. It builds its fields from the view, tracks the original values for `changed`, checks problems, and `submit` builds the `Save` event with only what changed. Actions are Test and Disconnect.
- `integrations/page/keys.rs` and `page/pointer.rs`: `integration_page_key` is placed in `handle_key` right after `workflow_key`. `integration_page_mouse` is placed in `mouse_before_panels`, which feeds presses and hover to the laid-out panel at its origin, as `form_mouse` does.

Other app changes:

- `act_agents` sends a left click on an Integrations row to `select_integration_page` and keeps the vault entry and right-click menu as they are.
- `empty.rs`: `app_empty()` for Integrations becomes `!self.integration_draws_center()`, with the new empty messages. `no_agent_on_screen()` also counts `integration_draws_center()`.
- `set_integrations` calls the page's reload, and resolves `saving` when a newer note for the page's integration arrives.

Rendering:

- New `renderer/integration_page.rs`. `render_content_panels` returns early to it when `integration_draws_center()`, like the workflow screen. It draws the agents panel, then the page panel using the shell's `titled_panel` (made `pub(super)`).
- Inside, the `FormPanel` is laid out at the body's width and painted from an offset that keeps the focused field or the buttons in view. It records the text fields and the drawn frame for the pointer.
- No file paints outside zui, so the `zui_only` allowlist stays as it is.

## Tests

Terminal UI:

- In-crate app tests in a new `src/app/tests/integration_page.rs`, next to the existing `tests/integrations.rs`:
  - A click selects and shows the page, and a right click still opens the menu. The existing click-opens-menu test changes to match.
  - Typing edits a setting and marks the form changed.
  - Save sends one `Save` with only the changes, and a success note reloads the form clean.
  - A failure note keeps the edits and shows the error.
  - Cancel and Esc put the values back, and Esc on a clean form closes the page.
  - A bad URL or number blocks Save with its error under the field.
  - The key field never shows its text, and copy refuses it.
  - Empty states.
- A black-box UI test in `aura-ui-terminal/tests/it/integration_page.rs` (with a `mod` line in `tests/it/main.rs`). It uses only the public API (`App`, `process_command`, `select_pane_tab`, `handle_mouse`, `handle_key`, `render` on a `TestBackend`). It clicks a row, sees the page, types a value, clicks Save, and reads the `UiEvent` from the channel.

Desktop:

- A snapshot module `src/shell/snapshot/integration_page.rs`, modelled on `edit_dialog.rs` (the desktop's UI tests need its private `Stage`).
- It opens INTEGRATIONS, clicks a row, checks the page is on screen with the secret masked, types with `Press`, clicks Save, asserts the event, and checks the page with `same_both_ways`.
- The existing `lists-integrations-menu` test already uses a right click, so it stays.

Unit tests for zui-kit FormPanel and the aura-ui types sit in their modules. The aura-app tests are listed above.

## Decisions

- **Desktop needs no separate page code.** The desktop draws the terminal UI's grid, so one implementation serves both apps, and each app gets its own UI test.
- **The menu stays.** A right click keeps its Connect, Settings, Test and Disconnect menu and its input-line prompts. Making those open the page instead is a follow-up.
- **Settings and Profile don't adopt FormPanel yet.** Their pages are lists of controls that act at once, with no typed text, and RUS531 is migrating the screens. Their read-only rows already use the shared list rows. FormPanel is the component to use once a Settings or Profile row needs in-place text editing.
- **Validation is checked in the UI and in the engine.** The UI mirrors the engine's checks so errors show under the field before anything is sent. A parity test keeps the two in step, and the engine stays the source of truth.
- **Esc on a clean page closes it.** Like Settings' Esc returning to the list, this goes back to the empty state.

## Coordination and shipping

RUS531 has been asked whether it is changing zui-kit's modal, `components/mod.rs`, `renderer/modals/form.rs`, `app/form_modal/*` or the integrations and shell renderers. Wait for its answer before editing those files, and work around anything it names.

Work on this task's branch (`git_start_task` "integrations page edit details in middle" if a fresh one is needed). Add changelog entries in `repos/aura-harness/changelog.d/<branch>.md` and `repos/zui/changelog.d/<branch>.md`.

Run these checks:

- In `repos/zui`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p zui-kit`.
- In `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-terminal -p aura-app -p aura-desktop`.
- `bash repos/aura-harness/scripts/check_file_size.sh`.

Then `git_ship`.
