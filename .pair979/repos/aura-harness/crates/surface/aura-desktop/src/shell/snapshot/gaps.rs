//! The space above the panels matches the space below them: from the
//! window's top edge down to the first panel's top border, and from the
//! panels' bottom border down to the window's bottom edge, measured in
//! the pixels the window shows at the sizes it is commonly opened at.

use crate::geom::Size;
use crate::shell::tests::{stage, Stage};
use crate::tab_bar;
use aura_ui_terminal::Pane;

/// Windows the panels are measured in: their size in a display's pixels
/// and the display's scale.
pub(super) const WINDOWS: [(f32, f32, f32); 5] = [
    (1320.0, 860.0, 1.0),
    (1280.0, 800.0, 1.0),
    (1440.0, 900.0, 1.0),
    (1920.0, 1080.0, 1.0),
    (2880.0, 1800.0, 2.0),
];

/// The window's pixel column through the middle of the agents panel, or
/// past the dock's icons in the footer lane under it when one sits there,
/// so only the panel is measured.
fn agents_column(stage: &Stage) -> usize {
    let shell = &stage.shell;
    let tui = &shell.tabs.front().tui;
    let agents = tui
        .pane_chrome()
        .iter()
        .find(|pane| pane.pane == Pane::Agents);
    let area = agents.expect("the agents panel is shown").area;
    let origin = shell.metrics.origin(shell.grid_area(), shell.cols);
    let mut middle = f32::from(area.x) + f32::from(area.width) / 2.0;
    let docked = tui.dock_chrome();
    let under_icon = |at: f32| {
        docked.iter().any(|cell| {
            let (x, right) = (f32::from(cell.area.x), f32::from(cell.area.right()));
            at > x - 1.0 && at < right + 1.0
        })
    };
    if under_icon(middle) {
        let past = docked.iter().map(|cell| cell.area.right()).max();
        middle = past.map_or(middle, |right| f32::from(right) + 2.5);
    }
    // Cell positions are a few thousand pixels at most.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x = (origin.x + middle * shell.metrics.cell.width) as usize;
    x
}

/// Clear pixels above the first one drawn under the tab bar, and below
/// the last one drawn, down the agents panel's middle.
fn gaps(stage: &mut Stage) -> (usize, usize) {
    let pixels = stage.pixels();
    let scene = stage.shell.frame(stage.now);
    let (width, height) = (scene.width as usize, scene.height as usize);
    let background = scene.background;
    let x = agents_column(stage);
    let inked = |y: usize| {
        let at = (y * width + x) * 4;
        pixels
            .get(at..at + 3)
            .is_some_and(|p| p != &background[..3])
    };
    // Whole pixels: the bar's height is rounded.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bar = tab_bar::height(&stage.shell.metrics) as usize;
    let top = (bar..height)
        .find(|&y| inked(y))
        .expect("the panel is drawn");
    let bottom = (bar..height).rev().find(|&y| inked(y)).unwrap_or(top);
    (top, height - 1 - bottom)
}

#[test]
fn the_panels_are_as_far_from_the_top_edge_as_from_the_bottom() {
    for (width, height, scale) in WINDOWS {
        let mut stage = stage();
        stage.seed(false);
        stage.shell.resized(Size::new(width, height), scale);
        let (above, below) = gaps(&mut stage);
        println!("{width}x{height} at {scale}x: {above} px above the panels, {below} below");
        assert!(
            above.abs_diff(below) <= 1,
            "{width}x{height} at {scale}x: {above} px above the panels, {below} below"
        );
    }
}
