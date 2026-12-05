//! The right-click menu as the window paints it: a card with a thin
//! rounded border, tall items and the highlight full bleed, opened on
//! the input's selected text.

use super::fixtures::seed;
use super::support::snapshot;
use crate::geom::Point;
use crate::shell::tests::stage;
use crate::tab_bar;
use winit::event::MouseButton;

#[test]
fn the_text_menu_is_a_card_with_its_highlight_full_bleed() {
    let mut h = stage();
    seed(&mut h);
    h.type_text("select some of this text");
    h.apply([]);
    h.shell.frame(h.now);
    let tui = &mut h.shell.tabs.front_mut().tui;
    tui.press_input_char(7, 2, false);
    tui.release_input_drag();
    let text = tui.hosted_input().expect("handed over").text;
    let (cell, area) = (h.shell.metrics.cell, h.shell.grid_area());
    let origin = h.shell.metrics.origin(area, h.shell.cols);
    let bar = tab_bar::height(&h.shell.metrics);
    let at = Point::new(
        origin.x + (f32::from(text.x) + 3.5) * cell.width,
        origin.y + bar + (f32::from(text.y) + 0.5) * cell.height,
    );
    h.shell.pointer_moved(at);
    h.shell.button(MouseButton::Right, true, h.now);
    h.shell.button(MouseButton::Right, false, h.now);
    h.apply([]);
    h.shell.frame(h.now);
    let shown = h.shell.text();
    for item in ["Cut", "Copy", "Paste", "Select all"] {
        assert!(shown.contains(item), "{item}: {shown}");
    }
    let menus = h.shell.tabs.front().tui.context_menu_areas();
    assert_eq!(menus.len(), 1, "one menu open");
    snapshot("text_menu", &mut h);
}
