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
    for target in [
        ShellApp::Settings,
        ShellApp::Dev,
        ShellApp::Profile,
        ShellApp::Home,
    ] {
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

/// The window's pixels of the dock cell `area`'s two columns: left,
/// top, width and height.
fn cell_pixels(stage: &Stage, area: ratatui::layout::Rect) -> (f32, f32, f32, f32) {
    let cell = stage.shell.metrics.cell;
    let middle = cell_point(stage, area.x, area.y);
    let (left, top) = (middle.x - cell.width / 2.0, middle.y - cell.height / 2.0);
    (left, top, f32::from(area.width) * cell.width, cell.height)
}

#[test]
fn each_dock_icon_is_a_square_button_drawn_at_the_small_icons_size() {
    use aura_ui::design::IconSize;
    let mut stage = stage();
    stage.seed(false);
    let scene = stage.shell.frame(stage.now).clone();
    let cell = stage.shell.metrics.cell;
    let size = IconSize::Small.pixels((cell.width, cell.height), (0.0, 0.0, 0.0));
    for target in ShellApp::ALL {
        let area = stage.shell.tabs.front().tui.dock_chrome()[target.index()].area;
        let icon = target.icon().expect("every app has an icon");
        // The button's text: the icon's private-use character, then the
        // blank cell it is drawn across, with no padding round it.
        let row = stage.shell.shown_row(area.y).into_owned();
        let x = usize::from(area.x);
        assert_eq!(row[x].symbol(), icon.hosted(), "{target:?}");
        assert_eq!(row[x + 1].symbol(), " ", "{target:?}");

        // The icon's ink is one square of the small icon's size, centred
        // in the two cells, give or take the pixel it may be nudged.
        let (left, top, width, height) = cell_pixels(&stage, area);
        let (x0, y0) = (
            (left + (width - size) / 2.0).round(),
            (top + (height - size) / 2.0).round(),
        );
        #[allow(clippy::cast_precision_loss)] // window pixels fit an f32
        let ink: Vec<_> = (scene.quads.iter())
            .filter(|quad| quad.fill == crate::scene::Fill::Mask)
            .map(|quad| {
                let (x, y) = (quad.x as f32, quad.y as f32);
                (x, y, x + quad.w as f32, y + quad.h as f32)
            })
            .filter(|&(x, y, right, bottom)| {
                x < left + width && right > left && y < top + height && bottom > top
            })
            .collect();
        let [(x, y, right, bottom)] = ink.as_slice() else {
            panic!("{target:?}: one icon in the cell, got {ink:?}");
        };
        assert!(*x >= x0 && *y >= y0, "{target:?}: {ink:?} from {x0},{y0}");
        let (x1, y1) = (x0 + size + 1.0, y0 + size + 1.0);
        assert!(
            *right <= x1 && *bottom <= y1,
            "{target:?}: {ink:?} to {x1},{y1}"
        );
        let drawn = (right - x).max(bottom - y);
        assert!(drawn >= size * 0.75, "{target:?}: {drawn} px of {size}");
    }
}

#[test]
fn a_dock_button_lights_across_both_its_cells() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let hover = stage.shell.tui_theme.colors.surface_hover;
    for target in ShellApp::ALL {
        let area = stage.shell.tabs.front().tui.dock_chrome()[target.index()].area;
        stage
            .shell
            .pointer_moved(cell_point(&stage, area.x, area.y));
        stage.draw();
        let row = stage.shell.shown_row(area.y).into_owned();
        let lit: Vec<bool> = (area.x - 1..=area.right())
            .map(|x| row[usize::from(x)].bg == hover)
            .collect();
        assert_eq!(lit, [false, true, true, false], "{target:?}");
    }
}
