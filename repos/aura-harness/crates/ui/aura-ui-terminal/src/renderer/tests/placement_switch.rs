use super::*;
use crate::app::HoverTarget;
use crossterm::event::{MouseButton, MouseEventKind};

#[test]
fn test_placement_switch_lights_under_the_pointer_and_turns_once_clicked() {
    let mut app = app_with_model(None);
    let (tx, _rx) = tokio::sync::mpsc::channel(16);
    app.link.event_tx = Some(tx);
    let colors = test_theme().colors;
    let buffer = render_buffer(&mut app, 120);
    let footer = buffer.area.height - 1;
    // `💻 local`: the laptop takes two cells, then a blank and the word.
    let (word, _) = find_cell(&buffer, footer, "local").expect("the switch ends the footer");
    let laptop = word - 3;
    assert_eq!(
        buffer[(laptop, footer)].symbol(),
        "💻",
        "this machine's mark"
    );
    let idle = buffer[(laptop, footer)].style();
    assert_eq!(idle.fg, Some(colors.muted));
    assert_ne!(idle.bg, Some(colors.surface_hover));

    // Lit like a button, a column either side of `💻 local`.
    mouse_at(&mut app, MouseEventKind::Moved, (laptop, footer));
    assert_eq!(app.hover(), Some(HoverTarget::PlacementSwitch));
    let buffer = render_buffer(&mut app, 120);
    for x in laptop - 1..=laptop + 8 {
        if x == laptop + 1 {
            // Under the wide laptop: the terminal paints it with the
            // glyph's own cell, and the buffer leaves it reset.
            continue;
        }
        let bg = buffer[(x, footer)].style().bg;
        assert_eq!(bg, Some(colors.surface_hover), "column {x}");
    }
    assert_ne!(
        buffer[(laptop - 2, footer)].style().bg,
        Some(colors.surface_hover)
    );
    assert_eq!(buffer[(laptop, footer)].style().fg, Some(colors.foreground));

    // The click opens the placement menu above the footer, and a click
    // on "Run in the cloud" shows the move on the next frame, unlit, and
    // it turns.
    pick_from_the_switch(&mut app, (laptop, footer), "Run in the cloud");
    let buffer = render_buffer(&mut app, 120);
    let (glyph, moving) =
        find_cell(&buffer, footer, "◐ moving to cloud").expect("the move shows at once");
    assert_eq!(moving.fg, Some(colors.success));
    assert_ne!(moving.bg, Some(colors.surface_hover));
    for _ in 0..3 {
        app.tick();
    }
    let buffer = render_buffer(&mut app, 120);
    assert_eq!(buffer[(glyph, footer)].symbol(), "◓", "a quarter turn on");
}

/// Click the switch at `switch`, see its menu open above the footer
/// with both placements, and click its item `item`.
fn pick_from_the_switch(app: &mut crate::App, switch: (u16, u16), item: &str) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), switch);
    let buffer = render_buffer(app, 120);
    let row = row_of(&buffer, item);
    assert!(row < switch.1, "the menu opens above the footer");
    row_of(&buffer, "Run on this machine");
    let (column, _) = find_cell(&buffer, row, item).expect("drawn");
    mouse_at(
        app,
        MouseEventKind::Down(MouseButton::Left),
        (column + 1, row),
    );
}
