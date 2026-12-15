use super::integrations::{cell_with, integrations_app, sent, views};
use super::*;
use crate::app::apps::PICK_INTEGRATION;
use crate::app::FieldId;
use crate::events::{
    IntegrationAction, IntegrationChanges, IntegrationCredentials, IntegrationFieldKind,
    IntegrationFieldValue, IntegrationNote, IntegrationView,
};

// ========================================================================
// INTEGRATIONS: an integration's page in the main panel
// ========================================================================

/// [`views`] with Runpod's settings typed: a number of dollars, a whole
/// number of GPUs.
fn typed_views() -> Vec<IntegrationView> {
    let mut rows = views();
    if let Some(runpod) = rows.get_mut(2) {
        runpod.config[0].kind = IntegrationFieldKind::Number {
            min: Some(0.0),
            max: None,
            integer: false,
        };
        runpod.config[1].kind = IntegrationFieldKind::Number {
            min: Some(0.0),
            max: Some(8.0),
            integer: true,
        };
    }
    rows
}

/// INTEGRATIONS with [`typed_views`], Runpod's page open by a click.
fn runpod_page() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, mut rx) = integrations_app();
    app.process_command(UiCommand::SetIntegrations(typed_views()));
    let at = cell_with(&mut app, "Runpod");
    click_at(&mut app, at);
    drawn_text(&mut app);
    while rx.try_recv().is_ok() {}
    (app, rx)
}

/// The text of the page's field `field`.
fn page_text(app: &mut App, field: usize) -> String {
    app.line_field_parts(FieldId::Page(field))
        .map(|parts| parts.text.clone())
        .unwrap_or_default()
}

/// Select all of field `field` and type `text` over it.
fn retype(app: &mut App, field: usize, text: &str) {
    app.focus_field(FieldId::Page(field));
    app.select_all_field(FieldId::Page(field));
    type_keys(app, text);
}

fn ctrl(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::CONTROL)
}

/// The list as the session sends it back after a Save on Runpod that
/// said `text`, Runpod's dollars now `dollars`.
fn runpod_said(dollars: &str, text: &str, ok: bool) -> UiCommand {
    let mut rows = typed_views();
    rows[2].config[0].value = Some(dollars.to_string());
    rows[2].note = Some(IntegrationNote {
        text: text.to_string(),
        ok,
        seq: 7,
    });
    UiCommand::SetIntegrations(rows)
}

#[test]
fn test_a_click_shows_the_integrations_page_in_the_main_panel() {
    let (mut app, _rx) = integrations_app();
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains(PICK_INTEGRATION), "{drawn}");
    let at = cell_with(&mut app, "Runpod");
    click_at(&mut app, at);
    assert_eq!(app.integration_page_id(), Some("runpod"));
    assert!(app.context_menu().is_none(), "a click opens no menu");
    assert_eq!(app.selected_integration(), 2);
    let drawn = drawn_text(&mut app);
    for text in [
        "RUNPOD",
        "Status",
        "What Runpod is",
        "Most dollars an hour",
        "2.5",
        "Most GPUs in one pod",
        "API key",
        "stored",
        "Test connection",
        "Disconnect",
        "Cancel",
        "Save",
    ] {
        assert!(drawn.contains(text), "{text:?} in\n{drawn}");
    }
    assert!(!drawn.contains(PICK_INTEGRATION), "{drawn}");
    let item = |app: &App| app.integration_page_id().map(str::to_owned);
    let at = cell_with(&mut app, "boxd");
    click_at(&mut app, at);
    assert_eq!(item(&app).as_deref(), Some("boxd"), "another row, its page");
}

#[test]
fn test_typing_edits_a_setting_and_save_sends_only_what_changed() {
    let (mut app, mut rx) = runpod_page();
    assert_eq!(page_text(&mut app, 0), "2.5");
    retype(&mut app, 0, "3");
    assert_eq!(page_text(&mut app, 0), "3");
    app.handle_key(ctrl(KeyCode::Enter));
    let Some((id, IntegrationAction::Save { changes })) = sent(&mut rx) else {
        panic!("no Save sent");
    };
    assert_eq!(id, "runpod");
    let expected = IntegrationChanges {
        config: vec![IntegrationFieldValue {
            key: "max_hourly_usd".into(),
            value: "3".into(),
        }],
        credentials: None,
    };
    assert_eq!(changes, expected);
    assert!(drawn_text(&mut app).contains("Saving…"));

    app.process_command(runpod_said("3", "saved", true));
    assert_eq!(page_text(&mut app, 0), "3", "reloaded from the list");
    let drawn = drawn_text(&mut app);
    assert!(!drawn.contains("Saving…"), "{drawn}");
    let notice = app.notification().map(|(text, _)| text.as_str());
    assert_eq!(notice, Some("Runpod: saved"));
}

#[test]
fn test_a_failed_save_keeps_the_edits_and_says_why() {
    let (mut app, mut rx) = runpod_page();
    retype(&mut app, 1, "4");
    app.handle_key(ctrl(KeyCode::Enter));
    assert!(sent(&mut rx).is_some());
    app.process_command(runpod_said("2.5", "runpod max_gpu_count: refused", false));
    assert_eq!(page_text(&mut app, 1), "4", "the edit stays");
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains("runpod max_gpu_count: refused"), "{drawn}");
}

#[test]
fn test_cancel_and_esc_put_the_values_back_then_esc_closes() {
    let (mut app, mut rx) = runpod_page();
    retype(&mut app, 0, "9");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(page_text(&mut app, 0), "2.5", "Esc put it back");
    assert_eq!(app.integration_page_id(), Some("runpod"));

    retype(&mut app, 0, "9");
    drawn_text(&mut app);
    let cancel = cell_with(&mut app, "Cancel");
    click_at(&mut app, cancel);
    assert_eq!(page_text(&mut app, 0), "2.5", "Cancel put it back");
    assert!(sent(&mut rx).is_none(), "nothing sent");

    app.handle_key(key(KeyCode::Esc));
    assert_eq!(
        app.integration_page_id(),
        None,
        "Esc on a clean page closes it"
    );
    assert!(drawn_text(&mut app).contains(PICK_INTEGRATION));
}

#[test]
fn test_save_does_nothing_until_something_changed() {
    let (mut app, mut rx) = runpod_page();
    app.handle_key(ctrl(KeyCode::Enter));
    let save = cell_with(&mut app, "Save");
    click_at(&mut app, save);
    assert!(sent(&mut rx).is_none());
}

#[test]
fn test_a_bad_value_blocks_the_save_with_its_error_under_it() {
    let (mut app, mut rx) = runpod_page();
    retype(&mut app, 1, "2.5");
    app.handle_key(ctrl(KeyCode::Enter));
    assert!(sent(&mut rx).is_none(), "refused before it is sent");
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains("must be a whole number"), "{drawn}");
    retype(&mut app, 1, "12");
    assert!(drawn_text(&mut app).contains("must be at most 8"));
}

#[test]
fn test_the_key_shows_as_dots_is_never_copied_and_goes_into_the_save() {
    let (mut app, mut rx) = runpod_page();
    let key_field = 2;
    retype(&mut app, key_field, "rp_secret");
    let drawn = drawn_text(&mut app);
    assert!(!drawn.contains("rp_secret"), "{drawn}");
    assert!(drawn.contains("•••••••••"), "{drawn}");
    app.select_all_field(FieldId::Page(key_field));
    assert_eq!(app.field_selected_text(FieldId::Page(key_field)), None);
    assert!(!app.copy_text_selection(), "nothing copied");
    app.handle_key(ctrl(KeyCode::Enter));
    let Some((_, action)) = sent(&mut rx) else {
        panic!("no Save sent");
    };
    assert!(!format!("{action:?}").contains("rp_secret"));
    let IntegrationAction::Save { changes } = action else {
        panic!("not a Save");
    };
    let key = IntegrationCredentials::Key {
        secret: "rp_secret".into(),
    };
    assert_eq!(changes.credentials, Some(key));
    assert!(changes.config.is_empty());
}

#[test]
fn test_the_empty_states_say_what_there_is() {
    let (tx, _rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Integrations);
    assert!(drawn_text(&mut app).contains("Loading…"));
    app.process_command(UiCommand::SetIntegrations(Vec::new()));
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains("No integrations."), "{drawn}");
    assert!(app.app_empty());
}

#[test]
fn test_an_integration_gone_from_the_list_closes_its_page() {
    let (mut app, _rx) = runpod_page();
    let mut rows = views();
    rows.truncate(2);
    app.process_command(UiCommand::SetIntegrations(rows));
    assert_eq!(app.integration_page_id(), None);
}
