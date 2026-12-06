//! The Integrations panel: its plug just before BENCH's wrench, opening
//! its list with no heading over it, and its connected and not-connected
//! rows.

use super::*;
use crate::app::{AgentsTab, HoverTarget};
use crate::events::{IntegrationFieldView, IntegrationState, IntegrationView, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};

fn views() -> Vec<IntegrationView> {
    vec![
        IntegrationView {
            id: "github".to_string(),
            name: "GitHub".to_string(),
            icon: "⑂".to_string(),
            description: "Repositories, pull requests and pushes".to_string(),
            provides: vec!["pull requests on the REPO tab".to_string()],
            state: IntegrationState::Connected,
            status: "gh login".to_string(),
            takes_key: Some("Token".to_string()),
            login: Some("gh auth login".to_string()),
            ..IntegrationView::default()
        },
        IntegrationView {
            id: "boxd".to_string(),
            name: "boxd".to_string(),
            icon: "☁".to_string(),
            description: "Cloud machines for cloud agents".to_string(),
            state: IntegrationState::NotConnected,
            status: "add an api key".to_string(),
            takes_key: Some("API key".to_string()),
            config: vec![IntegrationFieldView {
                key: "console_url".to_string(),
                label: "Console URL".to_string(),
                value: None,
                ..IntegrationFieldView::default()
            }],
            ..IntegrationView::default()
        },
    ]
}

fn plug_cell(buffer: &ratatui::buffer::Buffer) -> (u16, u16) {
    let row = row_of(buffer, "🔌");
    let (column, _) = find_cell(buffer, row, "🔌").unwrap();
    (column, row)
}

/// The app with INTEGRATIONS' plug clicked, then the list sent.
pub(super) fn integrations_app() -> crate::App {
    let mut app = crate::App::new();
    let buffer = render_buffer(&mut app, 140);
    let at = plug_cell(&buffer);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    app.settle_tab_swipes();
    app.process_command(UiCommand::SetIntegrations(views()));
    app
}

#[test]
fn clicking_the_plug_opens_integrations_with_no_heading() {
    let mut app = integrations_app();
    assert_eq!(app.agents_tab(), AgentsTab::Integrations);
    let buffer = render_buffer(&mut app, 140);
    let bar = row_of(&buffer, "🔌");
    let under_the_bar = (bar + 1..buffer.area.height)
        .find(|&row| find_cell(&buffer, row, "INTEGRATIONS").is_some());
    assert_eq!(under_the_bar, None, "no INTEGRATIONS heading in the body");
    let (column, _) = plug_cell(&buffer);
    mouse_at(&mut app, MouseEventKind::Moved, (column, bar));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::AgentTab(AgentsTab::Integrations))
    );
}

#[test]
fn the_plug_sits_just_before_benchs_wrench() {
    let mut app = crate::App::new();
    let rows = render_rows(&mut app, 140);
    let bar = rows.iter().find(|row| row.contains("🔧")).unwrap();
    let plug = bar.find("🔌").expect("the plug is drawn");
    let wrench = bar.find("🔧").unwrap();
    assert!(plug < wrench, "{bar}");
    let between = &bar[plug + "🔌".len()..wrench];
    assert_eq!(between.trim(), "│", "neighbouring cells: {bar}");
    assert!(
        !bar.contains("INTEGRATIONS") && !bar.contains("INT "),
        "{bar}"
    );
}

#[test]
fn clicking_the_plug_opens_integrations_and_lights_it() {
    let mut app = crate::App::new();
    let buffer = render_buffer(&mut app, 140);
    let at = plug_cell(&buffer);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    app.settle_tab_swipes();
    assert_eq!(app.agents_tab(), AgentsTab::Integrations);
    let buffer = render_buffer(&mut app, 140);
    let (column, row) = plug_cell(&buffer);
    let lit = buffer[(column, row)].style();
    let colors = test_theme().colors;
    assert!(!lit.add_modifier.contains(Modifier::BOLD), "{lit:?}");
    assert_eq!(lit.fg, Some(colors.text));
    let edge = (0..column)
        .rev()
        .find(|&x| buffer[(x, row)].symbol() == "│")
        .expect("the tab edge");
    assert_eq!(buffer[(edge, row)].fg, colors.success);
    mouse_at(&mut app, MouseEventKind::Moved, (column, row));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::AgentTab(AgentsTab::Integrations))
    );
}

#[test]
fn each_integration_is_one_row_of_its_dot_and_name() {
    let mut app = integrations_app();
    let rows = render_rows(&mut app, 140);
    let github = line_with(&rows, "GitHub");
    assert_eq!(line_with(&rows, "boxd"), github + 1, "nothing between");
    let screen = rows.join("\n");
    for glyph in ["⑂", "☁"] {
        assert!(!screen.contains(glyph), "{glyph} is drawn:\n{screen}");
    }
    for helper in [
        "Repositories",
        "Cloud machines",
        "gh login",
        "add an api key",
        "Provides",
        "Connect",
        "Configure",
        "Disconnect",
    ] {
        assert!(!screen.contains(helper), "{helper:?} is drawn:\n{screen}");
    }

    // boxd's dot, hollow, is muted; its row is lit under the pointer.
    let theme = test_theme();
    let buffer = render_buffer(&mut app, 140);
    let boxd = row_of(&buffer, "boxd");
    let (column, _) = find_cell(&buffer, boxd, "○").unwrap();
    assert_eq!(buffer[(column, boxd)].fg, theme.colors.muted);
    let (name, _) = find_cell(&buffer, boxd, "boxd").unwrap();
    assert_eq!(buffer[(name, boxd)].bg, ratatui::style::Color::Reset);
    mouse_at(&mut app, MouseEventKind::Moved, (name, boxd));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(
        buffer[(name, boxd)].bg,
        theme.colors.surface_hover,
        "lit under the pointer"
    );
    let github = row_of(&buffer, "GitHub");
    let (column, _) = find_cell(&buffer, github, "●").unwrap();
    assert_eq!(buffer[(column, github)].fg, theme.colors.success);
}

/// Click the name of integration `name`'s row with `button`.
fn press_row(app: &mut crate::App, name: &str, button: MouseButton) {
    let buffer = render_buffer(app, 140);
    let row = row_of(&buffer, name);
    let (column, _) = find_cell(&buffer, row, name).unwrap();
    mouse_at(app, MouseEventKind::Down(button), (column, row));
    mouse_at(app, MouseEventKind::Up(button), (column, row));
}

/// Right-click the name of integration `name`'s row: its menu.
fn click_row(app: &mut crate::App, name: &str) {
    press_row(app, name, MouseButton::Right);
}

#[test]
fn connect_from_the_menu_asks_for_the_key_masked() {
    let mut app = integrations_app();
    click_row(&mut app, "boxd");
    let rows = render_rows(&mut app, 140);
    let boxd = line_with(&rows, "boxd");
    assert!(
        rows[boxd + 2].contains("Connect"),
        "the menu hangs below it"
    );
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_eq!(app.integration_prompt(), "boxd API key: ");
    assert!(app.integration_input_is_secret());
    for c in "bxd_secret".chars() {
        app.handle_key(KeyEvent::from(KeyCode::Char(c)));
    }
    let rows = render_rows(&mut app, 140);
    assert!(rows.iter().all(|row| !row.contains("bxd_secret")), "masked");
}

/// INTEGRATIONS with `n` integrations, the first selected.
fn many(n: usize) -> crate::App {
    let mut app = integrations_app();
    let rows = (0..n)
        .map(|i| IntegrationView {
            id: format!("svc{i}"),
            name: format!("Service {i:02}"),
            description: format!("Thing {i:02}"),
            ..IntegrationView::default()
        })
        .collect();
    app.process_command(UiCommand::SetIntegrations(rows));
    app
}

#[test]
fn the_wheel_scrolls_the_rows_and_keys_leave_them_there() {
    let mut app = many(30);
    let rows = render_rows(&mut app, 140);
    assert!(rows.iter().any(|r| r.contains("Service 00")));
    let (column, row) = {
        let buffer = render_buffer(&mut app, 140);
        let row = row_of(&buffer, "Service 00");
        (5, row)
    };
    for _ in 0..4 {
        mouse_at(&mut app, MouseEventKind::ScrollDown, (column, row));
    }
    let rows = render_rows(&mut app, 140);
    assert!(
        rows.iter().all(|r| !r.contains("Service 00")),
        "scrolled past the first"
    );
    assert_eq!(app.selected_integration(), 0, "the highlight stays");

    app.handle_key(KeyEvent::from(KeyCode::Down));
    let rows = render_rows(&mut app, 140);
    assert_eq!(app.selected_integration(), 0, "the key went to the input");
    assert!(
        rows.iter().all(|r| !r.contains("Service 00")),
        "the rows stay where the wheel put them"
    );
}

/// Where the agents panel's row naming `name` puts its icon and its name:
/// the columns of the first `icon` and of `name` on the first row whose
/// left column shows `icon` some columns before `name`.
fn icon_and_name(buffer: &ratatui::buffer::Buffer, (icon, name): (&str, &str)) -> (u16, u16) {
    (0..buffer.area.height)
        .find_map(|row| {
            let (icon_at, _) = find_cell(buffer, row, icon)?;
            let (name_at, _) = find_cell(buffer, row, name)?;
            (icon_at < 30 && name_at > icon_at + 1).then_some((icon_at, name_at))
        })
        .unwrap_or_else(|| panic!("no {icon} … {name} row"))
}

#[test]
fn names_start_where_the_other_lists_names_do() {
    let mut app = integrations_app();
    let buffer = render_buffer(&mut app, 140);
    let integration = icon_and_name(&buffer, ("○", "boxd"));

    let mut app = crate::App::new();
    app.process_command(UiCommand::SetChannels(vec![
        crate::events::ChannelSummary {
            id: "c1".to_string(),
            slug: "zode".to_string(),
            title: "Zode".to_string(),
            ..crate::events::ChannelSummary::default()
        },
    ]));
    app.handle_key(KeyEvent::new(
        KeyCode::Char('1'),
        crossterm::event::KeyModifiers::ALT,
    ));
    let buffer = render_buffer(&mut app, 140);
    let channel = icon_and_name(&buffer, ("#", "zode"));
    assert_eq!(
        integration, channel,
        "the dot and the name line up with CHANNELS'"
    );
}

#[test]
fn a_click_on_a_row_shows_its_page_and_selects_it() {
    let mut app = integrations_app();
    press_row(&mut app, "boxd", MouseButton::Left);
    assert_eq!(app.integration_page_id(), Some("boxd"));
    assert!(app.context_menu().is_none());
    let rows = render_rows(&mut app, 140);
    assert!(line_with(&rows, "Console URL") > 0, "{rows:#?}");
    let buffer = render_buffer(&mut app, 140);
    let row = row_of(&buffer, "boxd");
    let (column, _) = find_cell(&buffer, row, "boxd").unwrap();
    assert_ne!(
        buffer[(column, row)].bg,
        buffer[(column, row + 1)].bg,
        "its row is lit as picked"
    );
}

#[test]
fn a_right_click_on_a_row_opens_that_integrations_menu() {
    let mut app = integrations_app();
    click_row(&mut app, "boxd");
    assert!(
        matches!(
            app.context_menu().map(|menu| &menu.target),
            Some(crate::app::MenuTarget::Integration(id)) if id == "boxd"
        ),
        "boxd's menu"
    );
    assert_eq!(app.selected_integration(), 1, "and its row is highlighted");
}

#[test]
fn a_row_still_being_checked_shows_a_quiet_dot_and_the_list_is_not_loading() {
    let mut app = integrations_app();
    let mut rows = views();
    rows[1].state = IntegrationState::Checking;
    rows[1].status = "checking…".to_string();
    app.process_command(UiCommand::SetIntegrations(rows));
    let buffer = render_buffer(&mut app, 140);
    let boxd = row_of(&buffer, "boxd");
    let (column, _) = find_cell(&buffer, boxd, "●").expect("a filled dot");
    assert_eq!(buffer[(column, boxd)].fg, test_theme().colors.muted);
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(!screen.contains("Loading"), "{screen}");
    assert!(!screen.contains("checking"), "the status is not drawn");
}
