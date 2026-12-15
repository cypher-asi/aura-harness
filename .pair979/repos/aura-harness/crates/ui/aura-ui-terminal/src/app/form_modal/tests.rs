//! The dialog host with no screen: the key bridge, the text the modal is
//! shown, and the forms' own checks.

use super::keys::zui_key;
use super::props::input_state;
use super::*;
use crate::app::line_select::LineSelection;
use crate::events::{VaultKind, WorkflowRequest};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zui::event::KeyCode as ZuiKey;

#[test]
fn back_tab_reaches_the_modal_as_shift_tab() {
    let Some(zui::Event::Key(key)) = zui_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE))
    else {
        panic!("a key");
    };
    assert_eq!(key.code, ZuiKey::Tab);
    assert!(key.modifiers.shift);
}

#[test]
fn the_modal_is_shown_the_window_of_a_text_with_its_caret_and_selection_in_chars() {
    let text = "héllo world";
    // The caret after "héllo", "llo" selected back from it.
    let selection = LineSelection::new(3, 6, text);
    let shown = input_state(text, (6, Some(&selection)), 1..text.len());
    assert_eq!(shown.text, "éllo world");
    assert_eq!(shown.caret, 4, "chars from the shown start");
    assert_eq!(shown.selection(), Some((1, 4)));
}

#[test]
fn a_secret_moves_its_rows_with_the_kind_and_needs_a_logins_username() {
    let mut open = OpenForm::new(FormKind::Secret(SecretForm::default()));
    assert_eq!(open.kind.form().fields().len(), 3, "Kind, Name, Value");
    open.kind.form_mut().cycle(0, false);
    open.kind.form_mut().cycle(0, false);
    let labels: Vec<String> = open
        .kind
        .form()
        .fields()
        .into_iter()
        .map(|f| f.label)
        .collect();
    assert_eq!(labels, ["Kind", "Name", "Username", "Value"]);
    open.focus(1);
    open.paste("otoy");
    open.focus(3);
    open.paste("pw");
    assert!(matches!(open.submit(), FormOutcome::Stay));
    assert_eq!(open.focused_field(), Some(2), "the username is asked for");
    open.paste("alice");
    match open.submit() {
        FormOutcome::Send(UiEvent::Vault(crate::events::VaultAction::Add {
            kind,
            username,
            ..
        })) => {
            assert_eq!(kind, VaultKind::Login);
            assert_eq!(username.as_deref(), Some("alice"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_workflow_name_is_trimmed_and_an_agent_name_checked_as_the_registry_does() {
    let mut open = OpenForm::new(FormKind::Name(NameForm::new(NameTarget::Workflow)));
    open.paste("  Nightly build ");
    assert!(matches!(
        open.submit(),
        FormOutcome::Send(UiEvent::WorkflowRequest(WorkflowRequest::Create { name }))
            if name == "Nightly build"
    ));
    for (name, valid) in [
        ("reviewer", true),
        ("a_b-2", true),
        ("-x", false),
        ("_x", false),
        ("two words", false),
    ] {
        assert_eq!(named::is_valid_agent_name(name), valid, "{name}");
    }
    assert!(!named::is_valid_agent_name(&"a".repeat(41)));
    assert!(secret::is_valid_entry_name("otoy.main_2-x"));
    assert!(!secret::is_valid_entry_name("Otoy"));
}
