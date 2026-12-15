use super::super::context_menu::MenuItem;
use super::*;
use crate::clipboard::Clipboard;
use crate::events::{
    IntegrationAction, IntegrationFieldView, IntegrationNote, IntegrationState, IntegrationView,
};

// ========================================================================
// INTEGRATIONS: a row's menu, its settings, the key prompt and results
// ========================================================================

pub(super) fn view(id: &str, name: &str) -> IntegrationView {
    IntegrationView {
        id: id.to_string(),
        name: name.to_string(),
        icon: "◆".to_string(),
        description: format!("What {name} is"),
        ..IntegrationView::default()
    }
}

pub(super) fn field(key: &str, label: &str, value: Option<&str>) -> IntegrationFieldView {
    IntegrationFieldView {
        key: key.to_string(),
        label: label.to_string(),
        value: value.map(str::to_string),
        ..IntegrationFieldView::default()
    }
}

/// GitHub signed in with its CLI, boxd not connected, and Runpod
/// connected with a stored key and two settings.
pub(super) fn views() -> Vec<IntegrationView> {
    vec![
        IntegrationView {
            state: IntegrationState::Connected,
            takes_key: Some("Token".to_string()),
            login: Some("gh auth login".to_string()),
            ..view("github", "GitHub")
        },
        IntegrationView {
            takes_key: Some("API key".to_string()),
            ..view("boxd", "boxd")
        },
        IntegrationView {
            state: IntegrationState::Connected,
            takes_key: Some("API key".to_string()),
            stored: true,
            config: vec![
                field("max_hourly_usd", "Most dollars an hour", Some("2.5")),
                field("max_gpu_count", "Most GPUs in one pod", None),
            ],
            ..view("runpod", "Runpod")
        },
    ]
}

/// INTEGRATIONS in front, drawn, listing [`views`].
pub(super) fn integrations_app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Integrations);
    app.process_command(UiCommand::SetIntegrations(views()));
    drawn_text(&mut app);
    // The list asked for on showing the tab.
    while rx.try_recv().is_ok() {}
    (app, rx)
}

/// The first cell showing `text` on screen.
pub(super) fn cell_with(app: &mut App, text: &str) -> (u16, u16) {
    let drawn = drawn_text(app);
    let (row, line) = drawn
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(text))
        .unwrap_or_else(|| panic!("no {text}:\n{drawn}"));
    let column = line[..line.find(text).unwrap()].chars().count();
    (u16::try_from(column).unwrap(), u16::try_from(row).unwrap())
}

/// Open row `index`'s menu, as a click on it does.
fn open_menu_on(app: &mut App, index: usize) {
    app.open_integration_menu(index, ratatui::layout::Position::new(0, 0));
}

pub(super) fn sent(rx: &mut mpsc::Receiver<UiEvent>) -> Option<(String, IntegrationAction)> {
    match rx.try_recv() {
        Ok(UiEvent::Integration { id, action }) => Some((id, action)),
        _ => None,
    }
}

#[test]
fn test_a_rows_menu_offers_what_applies_to_it() {
    let (mut app, _rx) = integrations_app();
    open_menu_on(&mut app, 0);
    let target = app.context_menu().map(|menu| menu.target.clone());
    assert_eq!(target, Some(MenuTarget::Integration("github".to_string())));
    let signed_in = [MenuItem::Connect, MenuItem::Test, MenuItem::Disconnect];
    assert_eq!(menu_items(&app), signed_in, "no settings to show");
    app.handle_key(key(KeyCode::Esc));
    assert!(app.context_menu().is_none());

    open_menu_on(&mut app, 1);
    let not_connected = [MenuItem::Connect, MenuItem::Test];
    assert_eq!(menu_items(&app), not_connected, "nothing to disconnect");
    app.handle_key(key(KeyCode::Esc));
    open_menu_on(&mut app, 2);
    let all = [
        MenuItem::Connect,
        MenuItem::Settings,
        MenuItem::Test,
        MenuItem::Disconnect,
    ];
    assert_eq!(menu_items(&app), all);
    assert_eq!(app.selected_integration(), 2);
}

#[test]
fn test_a_row_still_being_checked_offers_no_disconnect() {
    let (mut app, _rx) = integrations_app();
    let mut rows = views();
    rows[1].state = IntegrationState::Checking;
    app.process_command(UiCommand::SetIntegrations(rows));
    open_menu_on(&mut app, 1);
    assert_eq!(menu_items(&app), [MenuItem::Connect, MenuItem::Test]);
}

#[test]
fn test_a_right_click_on_a_row_opens_its_menu_there() {
    let (mut app, _rx) = integrations_app();
    let at = cell_with(&mut app, "boxd");
    app.handle_mouse(mouse(MouseEventKind::Moved, at.0, at.1));
    assert_eq!(app.hover(), Some(HoverTarget::IntegrationRow(1)));
    let right = MouseEventKind::Down(MouseButton::Right);
    app.handle_mouse(mouse(right, at.0, at.1));
    let menu = app.context_menu().expect("a right click opens the menu");
    assert_eq!(menu.target, MenuTarget::Integration("boxd".to_string()));
    assert_eq!((menu.anchor.x, menu.anchor.y), at);
    assert_eq!(app.selected_integration(), 1);
    assert_eq!(app.integration_page_id(), None, "no page for a menu");
    let drawn = drawn_text(&mut app);
    assert!(
        drawn.contains("Connect") && drawn.contains("Test"),
        "{drawn}"
    );

    app.handle_key(key(KeyCode::Esc));
    right_click_on_where(&mut app, "Runpod", |_| true);
    let target = app.context_menu().map(|menu| menu.target.clone());
    assert_eq!(target, Some(MenuTarget::Integration("runpod".to_string())));
}

#[test]
fn test_letters_type_into_the_input_instead_of_acting() {
    let (mut app, mut rx) = integrations_app();
    type_keys(&mut app, "cetdr");
    assert_eq!(app.input(), "cetdr");
    assert_eq!(app.state(), AppState::Idle);
    assert!(app.context_menu().is_none());
    assert!(rx.try_recv().is_err(), "no action, no new list");
}

#[test]
fn test_the_key_pastes_with_ctrl_v_or_the_input_boxs_right_click_menu() {
    let (mut app, mut rx) = integrations_app();
    open_menu_on(&mut app, 1);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.integration_prompt(), "boxd API key: ");
    assert!(app.integration_input_is_secret());

    app.handle_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL));
    assert!(app.take_paste_request(), "Ctrl+V reads the clipboard");
    assert_eq!(app.input(), "", "and types no v");
    app.paste_clipboard(Ok(Clipboard::Text("bxd_".to_string())));

    drawn_text(&mut app);
    let input = app.areas.input.expect("the input box is drawn");
    let right = MouseEventKind::Down(MouseButton::Right);
    app.handle_mouse(mouse(right, 0, 0));
    assert!(app.context_menu().is_none(), "outside the input box");
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    app.handle_mouse(mouse(right, input.x + 2, input.y + 1));
    let menu = app
        .context_menu()
        .expect("a right click in the box opens the menu");
    assert!(
        menu.is_disabled(MenuItem::Copy) && menu.is_disabled(MenuItem::Cut),
        "a secret is never copied, selected or not"
    );
    let rows = drawn_text(&mut app);
    assert!(rows.contains("Paste"), "drawn over the prompt:\n{rows}");
    app.handle_key(key(KeyCode::Enter));
    assert!(app.take_paste_request(), "Paste reads the clipboard");
    app.paste_clipboard(Ok(Clipboard::Text(" bxd_secret\n".to_string())));
    assert_eq!(app.input(), "bxd_secret", "over the selected text");

    app.handle_key(key(KeyCode::Enter));
    let Some((id, IntegrationAction::Connect { secret })) = sent(&mut rx) else {
        panic!("no Connect sent");
    };
    assert_eq!((id.as_str(), secret.as_str()), ("boxd", "bxd_secret"));
    assert_eq!(app.integrations()[1].state, IntegrationState::Busy);
}

#[test]
fn test_settings_lists_each_setting_and_asks_for_the_one_picked() {
    use super::super::SubmenuEntry::Setting;
    let (mut app, mut rx) = integrations_app();
    open_menu_on(&mut app, 2);
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Right));
    let entries = app
        .context_menu()
        .and_then(|menu| menu.submenu.as_ref())
        .map(|submenu| submenu.entries.clone());
    let both = vec![
        Setting("max_hourly_usd".to_string()),
        Setting("max_gpu_count".to_string()),
    ];
    assert_eq!(entries, Some(both));
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains("Most dollars an hour  2.5"), "{drawn}");

    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.integration_prompt(), "Runpod Most GPUs in one pod: ");
    assert!(!app.integration_input_is_secret());
    type_keys(&mut app, "4");
    app.handle_key(key(KeyCode::Enter));
    let Some((id, IntegrationAction::Configure { key, value })) = sent(&mut rx) else {
        panic!("no Configure sent");
    };
    assert_eq!(
        (id.as_str(), key.as_str(), value.as_str()),
        ("runpod", "max_gpu_count", "4")
    );
}

/// [`views`] with GitHub's last action having said `text`.
fn github_said(text: &str, ok: bool, seq: u64) -> UiCommand {
    let mut rows = views();
    rows[0].note = Some(IntegrationNote {
        text: text.to_string(),
        ok,
        seq,
    });
    UiCommand::SetIntegrations(rows)
}

/// Run Test from GitHub's menu.
fn test_github(app: &mut App) {
    open_menu_on(app, 0);
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
}

#[test]
fn test_what_an_action_said_shows_once_as_a_notice() {
    let (mut app, mut rx) = integrations_app();
    test_github(&mut app);
    assert!(matches!(sent(&mut rx), Some((_, IntegrationAction::Test))));
    app.process_command(github_said("gh signed in as octocat", true, 1));
    let notice = (
        "GitHub: gh signed in as octocat".to_string(),
        NotificationType::Success,
    );
    assert_eq!(app.notification(), Some(&notice));

    app.notifications.show(None);
    app.process_command(github_said("gh signed in as octocat", true, 1));
    assert_eq!(app.notification(), None, "shown already");
    test_github(&mut app);
    app.process_command(github_said("gh signed in as octocat", true, 2));
    assert_eq!(
        app.notification(),
        Some(&notice),
        "the same words, a new test"
    );
}

#[test]
fn test_a_failure_shows_as_an_error_and_others_results_not_at_all() {
    let (mut app, _rx) = integrations_app();
    app.process_command(github_said("signed out elsewhere", false, 1));
    assert_eq!(app.notification(), None, "this UI asked for nothing");

    test_github(&mut app);
    app.process_command(github_said(
        "github answered 401: Bad credentials",
        false,
        2,
    ));
    let error = (
        "github answered 401: Bad credentials".to_string(),
        NotificationType::Error,
    );
    assert_eq!(app.notification(), Some(&error), "it names itself already");
}

#[test]
fn test_a_login_connect_asks_the_username_then_the_masked_password() {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Integrations);
    let otoy = IntegrationView {
        takes_login: Some(crate::events::LoginLabels {
            username: "OTOY username".to_string(),
            password: "Password".to_string(),
        }),
        ..view("otoy", "OTOY")
    };
    app.process_command(UiCommand::SetIntegrations(vec![otoy]));
    while rx.try_recv().is_ok() {}
    open_menu_on(&mut app, 0);
    assert_eq!(menu_items(&app), [MenuItem::Connect, MenuItem::Test]);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.integration_prompt(), "OTOY OTOY username: ");
    assert!(!app.integration_input_is_secret(), "the username shows");
    type_keys(&mut app, "alice");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.integration_prompt(), "OTOY Password: ");
    assert!(app.integration_input_is_secret());
    type_keys(&mut app, "hunter2");
    assert!(!drawn_text(&mut app).contains("hunter2"));
    app.handle_key(key(KeyCode::Enter));
    let Some((id, IntegrationAction::ConnectLogin { username, password })) = sent(&mut rx) else {
        panic!("no login sent");
    };
    assert_eq!(
        (id.as_str(), username.as_str(), password.as_str()),
        ("otoy", "alice", "hunter2")
    );
    assert_eq!(app.integrations()[0].state, IntegrationState::Busy);
}
