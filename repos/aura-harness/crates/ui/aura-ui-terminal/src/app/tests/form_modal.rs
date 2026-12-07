//! Every `+` dialog through the one modal (`form_modal`): Enter, Esc, a
//! required field, the buttons and a row under the pointer, then each
//! section's create flow end to end, down to the event it sends.

use super::*;
use crate::app::folder_picker::FolderPicker;
use crate::app::form_modal::{FormKind, NameForm, NameTarget, SecretForm};
use crate::events::{VaultAction, VaultKind, WorkflowRequest};
use zui_kit::ModalFocus;

fn app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(8);
    (App::new().with_event_sender(tx), rx)
}

/// `app` with NEW WORKFLOW open.
fn new_workflow() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app();
    app.open_form_dialog(FormKind::Name(NameForm::new(NameTarget::Workflow)));
    (app, rx)
}

/// Draw a frame and find the screen cell where `needle` starts.
fn cell_of(app: &mut App, needle: &str) -> (u16, u16) {
    let drawn = drawn_text(app);
    let (row, line) = drawn
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?}:\n{drawn}"));
    let column = line[..line.find(needle).unwrap()].chars().count();
    (u16::try_from(column).unwrap(), u16::try_from(row).unwrap())
}

fn workflow_named(rx: &mut mpsc::Receiver<UiEvent>, name: &str) -> bool {
    matches!(
        rx.try_recv(),
        Ok(UiEvent::WorkflowRequest(WorkflowRequest::Create { name: sent })) if sent == name
    )
}

fn ctrl_enter() -> KeyEvent {
    KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)
}

/// The text of the open dialog's field `field`.
fn field_text(app: &App, field: usize) -> String {
    let open = app.open_form().expect("a dialog");
    open.kind
        .form()
        .text(field)
        .expect("a text field")
        .text
        .clone()
}

#[test]
fn esc_cancels_and_enter_confirms_once_the_required_name_is_typed() {
    let (mut app, mut rx) = new_workflow();
    type_keys(&mut app, "lint");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.state(), AppState::Idle, "Esc closes it");
    assert!(rx.try_recv().is_err(), "and sends nothing");

    let (mut app, mut rx) = new_workflow();
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::Form, "an empty name is refused");
    assert!(drawn_text(&mut app).contains(zui_kit::modal::REQUIRED));
    assert_eq!(app.form_focus(), Some(ModalFocus::Field(0)));
    assert!(rx.try_recv().is_err());
    type_keys(&mut app, "lint");
    assert!(!drawn_text(&mut app).contains(zui_kit::modal::REQUIRED));
    app.handle_key(key(KeyCode::Enter));
    assert!(workflow_named(&mut rx, "lint"));
    assert_eq!(app.state(), AppState::Idle);
}

#[test]
fn a_click_on_cancel_closes_it_and_one_on_create_confirms() {
    let (mut app, mut rx) = new_workflow();
    type_keys(&mut app, "nightly");
    let cancel = cell_of(&mut app, "Cancel");
    click_at(&mut app, (cancel.0 + 1, cancel.1));
    assert_eq!(app.state(), AppState::Idle);
    assert!(rx.try_recv().is_err(), "Cancel sends nothing");

    let (mut app, mut rx) = new_workflow();
    type_keys(&mut app, "nightly");
    let create = cell_of(&mut app, "Create");
    click_at(&mut app, (create.0 + 1, create.1));
    assert!(workflow_named(&mut rx, "nightly"));
    assert_eq!(app.state(), AppState::Idle);
}

#[test]
fn a_press_on_a_rows_label_gives_it_the_keys() {
    let (mut app, _rx) = app();
    app.open_form_dialog(FormKind::Secret(SecretForm::default()));
    let value = cell_of(&mut app, "Value");
    click_at(&mut app, value);
    assert_eq!(
        app.form_focus(),
        Some(ModalFocus::Field(2)),
        "Kind, Name, Value"
    );
    type_keys(&mut app, "s3cret");
    assert_eq!(field_text(&app, 2), "s3cret");
    assert!(!drawn_text(&mut app).contains("s3cret"), "shown as dots");
}

#[test]
fn new_project_refuses_a_path_that_is_no_folder_and_opens_one_that_is() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut rx) = app();
    app.prompt_new_project();
    assert_eq!(app.state(), AppState::Form);
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    app.handle_paste("/no/such/folder");
    app.handle_key(ctrl_enter());
    assert_eq!(app.state(), AppState::Form);
    let drawn = drawn_text(&mut app);
    assert!(
        drawn.contains(crate::app::form_modal::NOT_A_FOLDER),
        "{drawn}"
    );
    assert!(rx.try_recv().is_err());

    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    app.handle_paste(&dir.path().display().to_string());
    assert!(!drawn_text(&mut app).contains(crate::app::form_modal::NOT_A_FOLDER));
    app.handle_key(ctrl_enter());
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CreateProject { folder, switch: true }) if folder == dir.path()
    ));
    assert_eq!(app.state(), AppState::Idle);
}

#[test]
fn browse_folders_fills_the_folder_with_the_one_picked() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut rx) = app();
    app.prompt_new_project();
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::SelectingFolder, "over NEW PROJECT");
    let nested = dir.path().join("repos/inner");
    std::fs::create_dir_all(&nested).unwrap();
    app.project_list.folder_picker = Some(FolderPicker::open(nested.clone()).unwrap());
    // The first row is "Use this folder".
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::Form, "NEW PROJECT is back");
    assert_eq!(field_text(&app, 0), nested.display().to_string());
    assert!(rx.try_recv().is_err(), "nothing until it is confirmed");
    let create = cell_of(&mut app, "Create");
    click_at(&mut app, create);
    assert!(
        matches!(rx.try_recv(), Ok(UiEvent::CreateProject { folder, switch: true }) if folder == nested)
    );
}

#[test]
fn new_agent_lowercases_its_name_and_refuses_one_the_registry_would() {
    let (mut app, mut rx) = app();
    app.open_form_dialog(FormKind::Name(NameForm::new(NameTarget::Agent)));
    type_keys(&mut app, "-Bad");
    assert_eq!(field_text(&app, 0), "-bad");
    app.handle_key(ctrl_enter());
    let drawn = drawn_text(&mut app);
    assert!(
        drawn.contains(crate::app::form_modal::AGENT_NAME_HINT),
        "{drawn}"
    );
    assert!(rx.try_recv().is_err());
    app.handle_key(key(KeyCode::Home));
    app.handle_key(key(KeyCode::Delete));
    app.handle_key(ctrl_enter());
    assert!(matches!(rx.try_recv(), Ok(UiEvent::CreateDefinition(name)) if name == "bad"));
}

#[test]
fn new_secret_sends_a_token_without_asking_a_username() {
    let (mut app, mut rx) = app();
    app.open_form_dialog(FormKind::Secret(SecretForm::default()));
    app.handle_key(key(KeyCode::Right));
    assert!(drawn_text(&mut app).contains("‹ Token ›"));
    assert!(!drawn_text(&mut app).contains("Username"));
    app.handle_key(key(KeyCode::Tab));
    type_keys(&mut app, "github.token");
    app.handle_key(key(KeyCode::Enter));
    type_keys(&mut app, "ghp_1");
    app.handle_key(key(KeyCode::Enter));
    let expected = VaultAction::Add {
        name: "github.token".to_string(),
        kind: VaultKind::Token,
        username: None,
        secret: "ghp_1".to_string(),
    };
    assert!(matches!(rx.try_recv(), Ok(UiEvent::Vault(action)) if action == expected));
}
