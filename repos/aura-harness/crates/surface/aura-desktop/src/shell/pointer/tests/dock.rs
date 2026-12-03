//! The dock's icons in the footer lane take clicks where the window
//! paints them.

use super::support::cell_point;
use super::*;
use aura_ui_terminal::ShellApp;
use winit::event::MouseButton;

#[test]
fn clicking_each_dock_icon_in_the_window_brings_its_app_to_the_front() {
    let mut stage = stage();
    stage.seed(false);
    for target in [ShellApp::Settings, ShellApp::Profile, ShellApp::Home] {
        stage.draw();
        let cell = stage.shell.tabs.front().tui.dock_chrome()[target.index()].area;
        let at = cell_point(&stage, cell.x + cell.width / 2, cell.y);
        stage.shell.pointer_moved(at);
        stage.shell.button(MouseButton::Left, true, stage.now);
        stage.shell.button(MouseButton::Left, false, stage.now);
        assert_eq!(stage.shell.tabs.front().tui.shell_app(), target);
    }
}

#[test]
fn hovering_a_dock_icon_names_its_app_beside_the_icons() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let cell = stage.shell.tabs.front().tui.dock_chrome()[ShellApp::Profile.index()].area;
    stage
        .shell
        .pointer_moved(cell_point(&stage, cell.x + 1, cell.y));
    stage.draw();
    let text = stage.shell.text();
    let row = text
        .lines()
        .nth(usize::from(cell.y))
        .expect("the footer row");
    assert!(row.contains("PROFILE"), "{row:?}");
}
