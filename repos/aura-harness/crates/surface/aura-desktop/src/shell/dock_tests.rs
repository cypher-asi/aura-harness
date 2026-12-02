//! The app shell in the window: the dock and the shortcuts reach Profile
//! and Settings, whose screens show no chat.

use super::keys::Press;
use super::tests::stage;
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
fn the_dock_is_drawn_under_the_agents_panel() {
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
    assert!(cells.iter().all(|cell| cell.area.y > agents.bottom() - 1));
    assert!(stage.shell.text().contains("SETTINGS"));
}
