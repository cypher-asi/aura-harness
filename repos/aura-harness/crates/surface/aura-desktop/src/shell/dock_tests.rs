//! The app shell in the window: the dock and the shortcuts reach Profile
//! and Settings, whose screens show no chat.

use super::super::keys::Press;
use super::stage;
use aura_ui_terminal::ShellApp;
use winit::keyboard::{ModifiersState, NamedKey};

#[test]
fn alt_shift_s_opens_settings_without_the_chat() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    assert!(stage.shell.text().contains("No messages yet"));
    stage.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    stage
        .shell
        .key_pressed(&Press::chord("s", "S", "S"), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Settings);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    assert!(
        text.contains("Appearance") && text.contains("Keyboard"),
        "{text}"
    );
    assert!(
        !text.contains("No messages yet"),
        "no chat under Settings:\n{text}"
    );
    // Esc goes back to Home and its chat.
    stage
        .shell
        .key_pressed(&Press::of(NamedKey::Escape), stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Home);
    assert!(stage.shell.text().contains("No messages yet"));
}

#[test]
fn the_dock_sits_in_the_footer_lane_under_the_agents_panel() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    let tui = &stage.shell.tabs.front().tui;
    let cells = tui.dock_chrome();
    assert_eq!(cells.len(), 3);
    let agents = tui
        .pane_chrome()
        .iter()
        .find(|pane| pane.pane == aura_ui_terminal::Pane::Agents)
        .map(|pane| pane.area)
        .expect("the agents panel");
    // The agents panel runs down to the footer row, the last above the
    // window's bottom edge, and the dock's icons are on it.
    assert_eq!(agents.bottom(), stage.shell.rows - 1);
    assert!(cells.iter().all(|cell| cell.area.y == agents.bottom()));
    let text = stage.shell.text();
    let lane: String = text
        .lines()
        .nth(usize::from(agents.bottom()))
        .expect("the footer row")
        .chars()
        .skip(usize::from(agents.x))
        .take(usize::from(agents.width))
        .collect();
    for app in ShellApp::ALL {
        assert!(!lane.contains(app.label()), "{lane:?}");
    }
    assert!(!lane.contains(['┌', '└', '│', '─']), "{lane:?}");
}

#[test]
fn profile_in_the_window_shows_the_zos_account_the_session_sent() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([aura_ui::UiCommand::SetModels {
        options: Vec::new(),
        current: String::new(),
        route: None,
        user: Some("Ada".into()),
        account: Some(aura_ui::events::ZosAccountView {
            zid: "0://ada".into(),
            user_id: "u-1815".into(),
            // 2025-06-15 15:06:40 UTC
            signed_in_at_ms: 1_750_000_000_000,
        }),
        plans: Vec::new(),
        thinking: None,
    }]);
    stage.shell.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;
    stage
        .shell
        .key_pressed(&Press::chord("p", "P", "P"), stage.now);
    stage.shell.modifiers = ModifiersState::empty();
    assert_eq!(stage.shell.tabs.front().tui.shell_app(), ShellApp::Profile);
    stage.shell.frame(stage.now);
    let text = stage.shell.text();
    for shown in ["0://ada", "u-1815", "2025-06-15 15:06 UTC"] {
        assert!(text.contains(shown), "{shown} missing:\n{text}");
    }
}
