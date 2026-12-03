//! The dock's icons in the footer lane take clicks where the window
//! paints them, light up square under the pointer and show no text.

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
fn hovering_a_dock_icon_lights_its_square_cell_and_shows_no_text() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let cell_px = stage.shell.metrics.cell;
    for target in ShellApp::ALL {
        let cell = stage.shell.tabs.front().tui.dock_chrome()[target.index()].area;
        // The cell's right column, where the window paints the icon's
        // second half, is over it too.
        let at = cell_point(&stage, cell.right() - 1, cell.y);
        stage.shell.pointer_moved(at);
        stage.draw();
        let cells = stage.shell.tabs.front().tui.dock_chrome();
        let hovered: Vec<ShellApp> = cells.iter().filter(|c| c.hovered).map(|c| c.app).collect();
        assert_eq!(hovered, [target]);
        // Every cell is the icon's two columns by one row: square on
        // the window's grid, to within a tenth, and all alike.
        for cell in &cells {
            assert_eq!((cell.area.width, cell.area.height), (2, 1), "{cell:?}");
        }
        let (wide, tall) = (2.0 * cell_px.width, cell_px.height);
        assert!((wide / tall - 1.0).abs() < 0.1, "{wide} x {tall}");
        let text = stage.shell.text();
        let row = text
            .lines()
            .nth(usize::from(cell.y))
            .expect("the footer row");
        for app in ShellApp::ALL {
            assert!(!row.contains(app.label()), "{target:?}: {row:?}");
        }
    }
}
