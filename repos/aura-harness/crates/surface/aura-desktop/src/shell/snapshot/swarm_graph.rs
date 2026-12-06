//! SWARM's graph under the window's pointer: drawn on the grid, it pans
//! and clicks as the GRAPH tab's canvas does (`App::pointer_canvas`). A
//! drag pans it by the pixel from anywhere and opens nothing, the wheel
//! and a touchpad pan it on each axis, and a press and release that did
//! not move works the slot under it.

use super::swarm::swarm_stage;
use crate::geom::Point;
use crate::shell::tests::Stage;
use crate::tab_bar;
use aura_ui_terminal::{ChatTab, SwarmView};
use ratatui::layout::Rect;
use winit::dpi::PhysicalPosition;
use winit::event::{MouseButton, MouseScrollDelta};

/// SWARM showing its graph, drawn.
fn graph_stage() -> Stage {
    let mut stage = swarm_stage();
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.set_swarm_view(SwarmView::Graph);
    stage.shell.frame(stage.now);
    stage
}

/// The graph as the pointer works it: where it is, and its pan.
fn canvas(stage: &Stage) -> (Rect, (f32, f32)) {
    let tui = &stage.shell.tabs.front().tui;
    let canvas = tui
        .pointer_canvas()
        .expect("the graph is the pointer's canvas");
    assert_eq!(tui.hosted_canvas(), None, "drawn on the grid");
    assert_eq!(canvas.zoom, 1.0);
    (canvas.area, canvas.pan)
}

/// The window point in the middle of grid cell `(x, y)`.
fn on_window(stage: &Stage, (x, y): (u16, u16)) -> Point {
    let metrics = stage.shell.metrics;
    let origin = metrics.origin(stage.shell.grid_area(), stage.shell.cols);
    let bar = tab_bar::height(&metrics);
    Point::new(
        origin.x + (f32::from(x) + 0.5) * metrics.cell.width,
        origin.y + (f32::from(y) + 0.5) * metrics.cell.height + bar,
    )
}

/// The grid cell `text` starts at inside the graph.
fn cell_of(stage: &Stage, text: &str) -> (u16, u16) {
    let (area, _) = canvas(stage);
    let cols = usize::from(stage.shell.cols);
    let symbol = |x: u16, y: u16| {
        let at = usize::from(y) * cols + usize::from(x);
        stage.shell.cells.get(at).map_or("", |cell| cell.symbol())
    };
    let chars: Vec<String> = text.chars().map(String::from).collect();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let here = (chars.iter().zip(x..)).all(|(c, x)| symbol(x, y) == c);
            if here {
                return (x, y);
            }
        }
    }
    panic!("no {text:?} in the graph");
}

#[test]
fn a_drag_pans_the_graph_by_the_pixel_from_anywhere_and_opens_nothing() {
    let mut stage = graph_stage();
    let (_, home) = canvas(&stage);
    // From the slot of W1, which a click opens.
    let from = on_window(&stage, cell_of(&stage, "W1"));
    let cell = stage.shell.metrics.cell;
    let to = Point::new(from.x + 5.0 * cell.width, from.y + 2.0 * cell.height);
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(to);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(stage.shell.tabs.front().tui.chat_tab(), ChatTab::Swarm);
    let (_, pan) = canvas(&stage);
    assert_eq!(pan, (home.0 - 5.0, home.1 - 2.0), "with the pointer");
}

#[test]
fn the_wheel_and_a_touchpad_pan_the_graph_as_they_pan_graphs_canvas() {
    let mut stage = graph_stage();
    let (area, home) = canvas(&stage);
    let middle = (area.x + area.width / 2, area.y + area.height / 2);
    stage.shell.pointer_moved(on_window(&stage, middle));
    stage
        .shell
        .wheel(MouseScrollDelta::LineDelta(0.0, -1.0), stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(
        canvas(&stage).1,
        (home.0, home.1 + 3.0),
        "three rows a notch"
    );

    let cell = stage.shell.metrics.cell;
    let swipe = PhysicalPosition::new(-2.0 * f64::from(cell.width), 0.0);
    stage
        .shell
        .wheel(MouseScrollDelta::PixelDelta(swipe), stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(
        canvas(&stage).1,
        (home.0 + 2.0, home.1 + 3.0),
        "a touchpad sideways, by what it says"
    );
}

#[test]
fn a_press_and_release_on_a_slot_opens_its_chat() {
    let mut stage = graph_stage();
    let at = on_window(&stage, cell_of(&stage, "W1"));
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.shell.frame(stage.now);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.chat_tab(), ChatTab::Chat, "the member's chat shows");
}
