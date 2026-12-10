//! Switching apps: the dock, the shortcuts, the commands and Esc, and
//! what Home keeps while another app is in front.

use super::super::tests_support::{alt_shift, app_with_agents, click, screen, text_of};
use super::*;
use crate::app::{AgentsTab, Dialog};
use crate::events::UiCommand;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

#[test]
fn the_app_starts_on_home() {
    let (app, _rx) = app_with_agents();
    assert_eq!(app.shell_app(), ShellApp::Home);
}

#[test]
fn alt_shift_letters_switch_apps_from_a_terminal_and_the_desktop() {
    let (mut app, _rx) = app_with_agents();
    // A terminal reports the shifted letter with Alt.
    app.handle_key(KeyEvent::new(KeyCode::Char('S'), KeyModifiers::ALT));
    assert_eq!(app.shell_app(), ShellApp::Settings);
    // The desktop reports the plain letter with Alt and Shift held.
    app.handle_key(alt_shift('p'));
    assert_eq!(app.shell_app(), ShellApp::Profile);
    app.handle_key(alt_shift('d'));
    assert_eq!(app.shell_app(), ShellApp::Dev);
    app.handle_key(KeyEvent::new(KeyCode::Char('D'), KeyModifiers::ALT));
    assert_eq!(app.shell_app(), ShellApp::Dev);
    app.handle_key(alt_shift('h'));
    assert_eq!(app.shell_app(), ShellApp::Home);
}

#[test]
fn dev_sits_in_the_dock_just_left_of_settings() {
    assert_eq!(
        ShellApp::ALL,
        [
            ShellApp::Home,
            ShellApp::Notes,
            ShellApp::Profile,
            ShellApp::Dev,
            ShellApp::Settings
        ]
    );
    for (index, app) in ShellApp::ALL.into_iter().enumerate() {
        assert_eq!(app.index(), index, "{app:?}");
    }
    assert_eq!(ShellApp::Dev.label(), "DEV");
    assert_eq!(ShellApp::Dev.icon(), Some(aura_ui::icon::Icon::Code));
    let (mut app, _rx) = app_with_agents();
    screen(&mut app);
    let cells = app.dock_chrome();
    assert_eq!(cells.len(), ShellApp::COUNT);
    let dev = cells[ShellApp::Dev.index()];
    let settings = cells[ShellApp::Settings.index()];
    assert_eq!((dev.app, settings.app), (ShellApp::Dev, ShellApp::Settings));
    assert!(dev.area.right() < settings.area.x, "{dev:?} {settings:?}");
    assert!(cells[ShellApp::Profile.index()].area.right() < dev.area.x);
}

#[test]
fn cycling_passes_dev_between_profile_and_settings() {
    let (mut app, _rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Profile);
    app.cycle_shell_app(true);
    assert_eq!(app.shell_app(), ShellApp::Dev);
    app.cycle_shell_app(true);
    assert_eq!(app.shell_app(), ShellApp::Settings);
    app.cycle_shell_app(false);
    assert_eq!(app.shell_app(), ShellApp::Dev);
}

#[test]
fn slash_dev_opens_features_and_esc_goes_home() {
    let (mut app, _rx) = app_with_agents();
    super::super::tests_support::submit(&mut app, "/dev");
    assert_eq!(app.shell_app(), ShellApp::Dev);
    assert_eq!(app.shell_area_names(), ["Features"]);
    let drawn = screen(&mut app);
    assert!(text_of(&drawn, "DEV").is_some(), "{drawn}");
    assert!(text_of(&drawn, "Features").is_some(), "{drawn}");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.shell_app(), ShellApp::Home);
}

#[test]
fn alt_with_a_lowercase_letter_is_left_to_the_chat() {
    let (mut app, _rx) = app_with_agents();
    app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT));
    assert_eq!(app.shell_app(), ShellApp::Home);
}

#[test]
fn commands_switch_apps_and_esc_goes_home() {
    let (mut app, _rx) = app_with_agents();
    super::super::tests_support::submit(&mut app, "/profile");
    assert_eq!(app.shell_app(), ShellApp::Profile);
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.shell_app(), ShellApp::Home);
    super::super::tests_support::submit(&mut app, "/settings notif");
    assert_eq!(app.shell_app(), ShellApp::Settings);
    assert_eq!(app.shell_screen().map(|s| s.area), Some(3));
    super::super::tests_support::submit(&mut app, "/home");
    // Typing goes to Settings' keys, not the input, while it is in front.
    assert_eq!(app.shell_app(), ShellApp::Settings);
    assert!(app.input().is_empty());
}

#[test]
fn clicking_a_dock_cell_brings_its_app_to_the_front() {
    let (mut app, _rx) = app_with_agents();
    for target in [
        ShellApp::Settings,
        ShellApp::Dev,
        ShellApp::Profile,
        ShellApp::Home,
    ] {
        screen(&mut app);
        let cell = app.dock_chrome()[target.index()].area;
        click(&mut app, cell.x + cell.width / 2, cell.y);
        assert_eq!(app.shell_app(), target);
    }
}

#[test]
fn a_click_between_or_after_the_icons_switches_nothing() {
    let (mut app, _rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Profile);
    screen(&mut app);
    let cells = app.dock_chrome();
    let gap = cells[ShellApp::Profile.index()].area.right();
    let after = cells[ShellApp::Settings.index()].area.right() + 2;
    for column in [gap, after] {
        click(&mut app, column, cells[0].area.y);
        assert_eq!(app.shell_app(), ShellApp::Profile, "column {column}");
        screen(&mut app);
    }
}

#[test]
fn the_dock_reports_its_cells_for_a_front_end() {
    let (mut app, _rx) = app_with_agents();
    screen(&mut app);
    let cells = app.dock_chrome();
    let apps: Vec<ShellApp> = cells.iter().map(|cell| cell.app).collect();
    assert_eq!(apps, ShellApp::ALL);
    assert!(cells[0].active && !cells[1].active);
}

#[test]
fn home_keeps_its_agent_and_app_across_a_round_trip() {
    let (mut app, _rx) = app_with_agents();
    app.process_command(crate::events::UiCommand::SetActiveAgent("bb".to_string()));
    app.show_agents_tab(AgentsTab::Roster);
    app.switch_shell_app(ShellApp::Settings);
    app.switch_shell_app(ShellApp::Home);
    assert_eq!(app.active_agent_id(), "bb");
    assert_eq!(app.agents_tab(), AgentsTab::Roster);
}

#[test]
fn a_modal_takes_keys_over_settings() {
    let (mut app, _rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Settings);
    app.open_dialog(Dialog::Help);
    app.handle_key(key(KeyCode::Esc));
    // Esc closed the help, and Settings stayed in front.
    assert!(app.modal().is_none());
    assert_eq!(app.shell_app(), ShellApp::Settings);
}

#[test]
fn profile_and_settings_hide_the_input_and_the_right_column() {
    let (mut app, _rx) = app_with_agents();
    let home = screen(&mut app);
    assert!(app.sandbox_panel_visible() || app.record_panel_visible());
    assert_eq!(app.dock_chrome().len(), ShellApp::COUNT, "{home}");
    app.switch_shell_app(ShellApp::Profile);
    let drawn = screen(&mut app);
    assert!(!app.sandbox_panel_visible() && !app.record_panel_visible());
    assert!(app.areas.input.is_none());
    assert!(text_of(&drawn, "OVERVIEW").is_some(), "{drawn}");
}

#[test]
fn profile_shows_the_name_plans_and_model_it_was_given() {
    let (mut app, _rx) = app_with_agents();
    app.account.user = Some("Ada".to_string());
    app.account.plans = vec!["Claude".to_string()];
    app.account.current_model = "opus".to_string();
    app.switch_shell_app(ShellApp::Profile);
    assert!(screen(&mut app).contains("Ada"));
    app.pick_shell_area(1);
    let drawn = screen(&mut app);
    assert!(
        drawn.contains("Claude") && drawn.contains("opus"),
        "{drawn}"
    );
}

#[test]
fn profile_signs_in_on_home_where_the_input_asks() {
    let (mut app, _rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Profile);
    // Into the page, on Sign in, and work it.
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.shell_app(), ShellApp::Home);
    assert_eq!(app.state(), crate::app::AppState::LoginEmail);
}

#[test]
fn profile_signs_out_when_signed_in() {
    let (mut app, mut rx) = app_with_agents();
    app.account.user = Some("Ada".to_string());
    app.switch_shell_app(ShellApp::Profile);
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(rx.try_recv(), Ok(crate::events::UiEvent::Logout)));
}

#[test]
fn a_hosted_chat_is_not_handed_over_under_profile_or_settings() {
    let (mut app, _rx) = app_with_agents();
    app.set_host_chat(true);
    screen(&mut app);
    for shell in [ShellApp::Profile, ShellApp::Settings] {
        app.switch_shell_app(shell);
        screen(&mut app);
        assert!(app.chat_view().is_none(), "{shell:?}");
        assert!(app.chat_clip().is_empty(), "{shell:?}");
    }
}

/// The session's model list for `user`, with `account` as its zID
/// session.
fn signed_in(user: &str, account: Option<crate::events::ZidAccountView>) -> UiCommand {
    UiCommand::SetModels {
        options: Vec::new(),
        current: String::new(),
        route: None,
        user: Some(user.to_string()),
        account,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    }
}

fn ada() -> crate::events::ZidAccountView {
    crate::events::ZidAccountView {
        email: "ada@example.com".to_string(),
        identity_id: "u-1815".to_string(),
        // 2025-06-15 15:06:40 UTC
        signed_in_at_ms: 1_750_000_000_000,
    }
}

#[test]
fn profile_shows_the_zid_email_identity_and_sign_in_date_the_session_sent() {
    let (mut app, _rx) = app_with_agents();
    app.process_command(signed_in("Ada", Some(ada())));
    app.switch_shell_app(ShellApp::Profile);
    let drawn = screen(&mut app);
    for shown in ["ada@example.com", "u-1815", "2025-06-15 15:06 UTC"] {
        assert!(drawn.contains(shown), "{shown} missing:\n{drawn}");
    }
    // Settings' Account area shows the same.
    app.switch_shell_app(ShellApp::Settings);
    app.pick_shell_area(4);
    let drawn = screen(&mut app);
    assert!(
        drawn.contains("ada@example.com") && drawn.contains("u-1815"),
        "{drawn}"
    );
}

#[test]
fn profile_says_not_available_for_a_sign_in_without_a_session() {
    let (mut app, _rx) = app_with_agents();
    app.process_command(signed_in("AURA_GATEWAY_JWT", None));
    app.switch_shell_app(ShellApp::Profile);
    let drawn = screen(&mut app);
    assert!(
        drawn.contains("zID") && drawn.contains("not available"),
        "{drawn}"
    );
}

#[test]
fn a_guest_sees_no_identity_rows_and_signing_out_clears_them() {
    let (mut app, _rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Profile);
    let drawn = screen(&mut app);
    assert!(
        !drawn.contains("Identity id") && !drawn.contains("Email"),
        "{drawn}"
    );

    app.process_command(signed_in("Ada", Some(ada())));
    app.process_command(UiCommand::SetModels {
        options: Vec::new(),
        current: String::new(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    let drawn = screen(&mut app);
    assert!(!drawn.contains("ada@example.com"), "{drawn}");
}
