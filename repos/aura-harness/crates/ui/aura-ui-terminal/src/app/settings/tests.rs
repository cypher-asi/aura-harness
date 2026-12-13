//! Settings: moving through the areas and rows with the keys and the
//! pointer, and what each row changes.

use super::super::tests_support::{app_with_agents, click, screen, submit, text_of};
use super::*;
use crate::app::ShellApp;
use crate::events::UiEvent;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Duration;

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::empty()));
}

fn settings_on(area: SettingsArea) -> (App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_agents();
    let name = SettingsArea::NAMES[SettingsArea::ALL.iter().position(|&a| a == area).unwrap()];
    submit(&mut app, &format!("/settings {name}"));
    (app, rx)
}

#[test]
fn every_area_is_listed_appearance_first() {
    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    let drawn = screen(&mut app);
    for name in SettingsArea::NAMES {
        assert!(drawn.contains(name), "{name} in {drawn}");
    }
    assert_eq!(app.shell_screen().map(|s| s.area), Some(0));
}

#[test]
fn areas_are_found_by_name_or_prefix_in_any_case() {
    assert_eq!(SettingsArea::named("KEY"), Some(SettingsArea::Keyboard));
    assert_eq!(SettingsArea::named("perm"), Some(SettingsArea::Permissions));
    assert_eq!(SettingsArea::named(""), None);
    assert_eq!(SettingsArea::named("colors"), None);
}

#[test]
fn up_and_down_pick_areas_and_stop_at_the_ends() {
    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    press(&mut app, KeyCode::Up);
    assert_eq!(app.shell_screen().map(|s| s.area), Some(0));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(app.shell_screen().map(|s| s.area), Some(2));
    for _ in 0..10 {
        press(&mut app, KeyCode::Down);
    }
    assert_eq!(app.shell_screen().map(|s| s.area), Some(5));
}

#[test]
fn enter_moves_into_the_page_and_esc_back_to_the_list_then_home() {
    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    press(&mut app, KeyCode::Enter);
    let screen_state = *app.shell_screen().unwrap();
    assert_eq!(screen_state.focus, crate::app::shell::ScreenFocus::Page);
    // The first control, past the heading.
    assert_eq!(screen_state.row, 1);
    press(&mut app, KeyCode::Esc);
    assert_eq!(
        app.shell_screen().map(|s| s.focus),
        Some(crate::app::shell::ScreenFocus::List)
    );
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.shell_app(), ShellApp::Home);
}

#[test]
fn a_page_without_controls_keeps_the_list() {
    let (mut app, _rx) = settings_on(SettingsArea::Keyboard);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.shell_screen().map(|s| s.focus),
        Some(crate::app::shell::ScreenFocus::List)
    );
}

#[test]
fn appearance_rows_flip_night_mode_and_border_lines() {
    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.appearance().mode, aura_ui::ThemeMode::Day);
    // Past the tab style row.
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char(' '));
    assert!(!app.appearance().borders.left);
    // The front end takes the change to redraw with and keep.
    assert!(app.take_appearance_change().is_some());
    assert!(screen(&mut app).contains("day"));
}

#[test]
fn each_panel_has_a_border_row_that_flips_only_its_panel() {
    use aura_ui::{BorderPanel, PanelBorders};

    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    let drawn = screen(&mut app);
    for panel in BorderPanel::ALL {
        assert!(drawn.contains(panel.label()), "{panel:?} in {drawn}");
    }
    press(&mut app, KeyCode::Enter);
    // Past the tab style row.
    press(&mut app, KeyCode::Down);
    for panel in BorderPanel::ALL {
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(
            app.appearance().borders,
            PanelBorders::all(true).with(panel, false),
            "{panel:?}"
        );
        assert!(app.take_appearance_change().is_some(), "{panel:?} is kept");
        press(&mut app, KeyCode::Char(' '));
        assert!(app.appearance().borders.all_on(), "{panel:?} back on");
        assert!(app.take_appearance_change().is_some());
    }
}

#[test]
fn the_tab_style_row_steps_through_the_styles_both_ways() {
    use aura_ui::TabStyle;

    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    let drawn = screen(&mut app);
    assert!(drawn.contains("Tab style"), "{drawn}");
    assert!(drawn.contains("Full"), "the default: {drawn}");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Down);
    for (key, style) in [
        (KeyCode::Enter, TabStyle::Bottom),
        (KeyCode::Char(' '), TabStyle::Borderless),
        (KeyCode::Right, TabStyle::Full),
        (KeyCode::Left, TabStyle::Borderless),
        (KeyCode::Left, TabStyle::Bottom),
    ] {
        press(&mut app, key);
        assert_eq!(app.appearance().tab_style, style, "{key:?}");
        let kept = app.take_appearance_change().expect("kept for the next run");
        assert_eq!(kept.tab_style, style);
    }
    assert!(screen(&mut app).contains("Bottom border"));
    assert_eq!(
        app.appearance().mode,
        aura_ui::ThemeMode::Night,
        "mode alone"
    );
}

#[test]
fn the_icon_font_row_turns_on_carbons_characters_in_a_terminal() {
    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    assert!(screen(&mut app).contains("Carbon icon font"));
    assert!(!app.host_icons(), "off by default");
    press(&mut app, KeyCode::Enter);
    // Past the tab style row and the four panels' border rows.
    for _ in 0..6 {
        press(&mut app, KeyCode::Down);
    }
    press(&mut app, KeyCode::Char(' '));
    assert!(app.appearance().icon_font);
    assert!(app.host_icons());
    assert_eq!(app.icon(crate::Icon::Add), crate::Icon::Add.hosted());
    let kept = app.take_appearance_change().expect("kept for the next run");
    assert!(kept.icon_font);
}

#[test]
fn a_front_end_that_draws_icons_has_no_icon_font_row() {
    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    app.set_host_icons(true);
    assert!(!screen(&mut app).contains("Carbon icon font"));
}

#[test]
fn notification_rows_change_the_alerts() {
    let (mut app, _rx) = settings_on(SettingsArea::Notifications);
    let before = *app.alert_settings();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.alert_settings().bell, !before.bell);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.alert_settings().desktop, !before.desktop);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.alert_settings().notify_after, Duration::from_secs(30));
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    assert_eq!(app.alert_settings().notify_after, Duration::ZERO);
}

#[test]
fn model_rows_step_thinking_and_the_plan_fallback() {
    let (mut app, mut rx) = settings_on(SettingsArea::Models);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SetThinking(Some(level))) if level == "off"));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SetPlanFallback(Some(v))) if v == "default"),);
    press(&mut app, KeyCode::Right);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SetPlanFallback(Some(v))) if v == "zos"));
}

#[test]
fn the_model_row_opens_the_model_selector() {
    let (mut app, _rx) = settings_on(SettingsArea::Models);
    app.account.models = vec![crate::events::ModelOptionView {
        id: "opus".to_string(),
        label: "Opus".to_string(),
        local: false,
        installed: true,
        group: "Cloud".to_string(),
        provider: None,
        available: true,
        context_window: None,
    }];
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.modal(),
        Some(crate::app::ModalKind::Dialog(
            crate::app::Dialog::ModelSelector
        ))
    );
}

#[test]
fn the_approval_row_steps_the_level_of_the_agent_on_screen() {
    let (mut app, mut rx) = settings_on(SettingsArea::Permissions);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let Ok(UiEvent::SetApproval { agent_id, level }) = rx.try_recv() else {
        panic!("no approval asked for");
    };
    assert_eq!(
        (agent_id.as_str(), level),
        ("aa", crate::ApprovalLevel::Strict)
    );
}

#[test]
fn clicking_an_area_then_a_row_works_it() {
    let (mut app, _rx) = settings_on(SettingsArea::Appearance);
    let drawn = screen(&mut app);
    let (x, y) = text_of(&drawn, "Notifications").expect("the area is listed");
    click(&mut app, x, y);
    assert_eq!(app.shell_screen().map(|s| s.area), Some(3));
    let drawn = screen(&mut app);
    let (x, y) = text_of(&drawn, "Terminal bell").expect("the row is drawn");
    let before = app.alert_settings().bell;
    click(&mut app, x, y);
    assert_eq!(app.alert_settings().bell, !before);
}

/// The phone link events `rx` holds now, in order.
fn phone_link_events(rx: &mut tokio::sync::mpsc::Receiver<UiEvent>) -> Vec<bool> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::SetPhoneLink(on) => Some(on),
            _ => None,
        })
        .collect()
}

#[test]
fn the_phone_link_row_shows_once_the_session_has_one_and_asks_to_flip_it() {
    let (mut app, mut rx) = settings_on(SettingsArea::Account);
    assert!(
        !screen(&mut app).contains(phone::SHARE_LABEL),
        "no phone link here"
    );
    app.process_command(crate::events::UiCommand::SetPhoneLink(false));
    let drawn = screen(&mut app);
    let (x, y) = text_of(&drawn, phone::SHARE_LABEL).expect("the row is drawn");
    click(&mut app, x, y);
    assert_eq!(phone_link_events(&mut rx), [true]);
    assert_eq!(
        app.account.phone_link,
        Some(false),
        "the session says when it changed"
    );
    app.process_command(crate::events::UiCommand::SetPhoneLink(true));
    let rows = app.shell_page_rows();
    let row = rows.iter().find(|row| row.label == phone::SHARE_LABEL);
    assert_eq!(row.map(|row| row.value.as_str()), Some("on"));
    click(&mut app, x, y);
    assert_eq!(phone_link_events(&mut rx), [false]);
}

#[test]
fn an_unknown_area_says_which_there_are() {
    let (mut app, _rx) = app_with_agents();
    submit(&mut app, "/settings colours");
    assert_eq!(app.shell_app(), ShellApp::Settings);
    assert!(screen(&mut app).contains("No settings area"));
}
