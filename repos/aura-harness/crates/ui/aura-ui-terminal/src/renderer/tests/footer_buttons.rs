//! The footer's text buttons, the placement switch and the context ring:
//! lit and clicked a column either side of their text, and the switch
//! marked as a text button for a front end that draws pixels.

use super::*;
use crate::app::HoverTarget;
use crate::components::text_button_mark;
use crate::events::{CallStats, UiCommand};
use crossterm::event::{MouseButton, MouseEventKind};

/// An agent whose last call counted 50k of a 200k window, so the footer
/// shows the ring past the switch.
fn app_with_ring() -> crate::App {
    let mut app = crate::App::new();
    app.process_command(UiCommand::CallStats(CallStats {
        model: "aura-claude-sonnet-4-6".to_string(),
        input_tokens: 50_000,
        context_limit: Some(200_000),
        ..CallStats::default()
    }));
    app
}

/// The columns of `row` whose cells carry a text-button mark, with the
/// width each says; each must say its label starts after one column.
fn marked(buffer: &ratatui::buffer::Buffer, row: u16) -> Vec<(u16, u16)> {
    (0..buffer.area.width)
        .filter_map(|x| {
            let (width, offset) = text_button_mark(&buffer[(x, row)])?;
            assert_eq!(offset, 1, "the label after the padding");
            Some((x, width))
        })
        .collect()
}

#[test]
fn test_the_switch_is_one_text_button_for_a_front_end_that_draws_icons() {
    let mut app = app_with_ring();
    app.set_host_icons(true);
    let buffer = render_buffer(&mut app, 170);
    let footer = buffer.area.height - 1;
    let cells = marked(&buffer, footer);
    let (first, width) = *cells.first().expect("the switch is marked");
    assert_eq!(usize::from(width), cells.len(), "one run: {cells:?}");
    assert!(
        cells
            .iter()
            .enumerate()
            .all(|(i, &(x, w))| { usize::from(x) == usize::from(first) + i && w == width }),
        "{cells:?}"
    );
    let text: String = (first..first + width)
        .map(|x| buffer[(x, footer)].symbol())
        .collect();
    assert!(
        text.starts_with(' ') && text.ends_with(" local "),
        "{text:?}"
    );
    let ring = app.context_ring_area().expect("the ring");
    assert!(first + width < ring.x, "the ring is not marked: {cells:?}");

    // A terminal shows plain cells.
    let mut plain = app_with_ring();
    let buffer = render_buffer(&mut plain, 170);
    assert!(marked(&buffer, buffer.area.height - 1).is_empty());
}

#[test]
fn test_the_ring_lights_and_takes_clicks_a_column_either_side() {
    let mut app = app_with_ring();
    render_buffer(&mut app, 170);
    let ring = app.context_ring_area().expect("the ring");
    let hover = test_theme().colors.surface_hover;
    for column in [ring.x - 1, ring.x, ring.right()] {
        mouse_at(&mut app, MouseEventKind::Moved, (column, ring.y));
        assert_eq!(app.hover(), Some(HoverTarget::ContextRing), "{column}");
        let buffer = render_buffer(&mut app, 170);
        let lit: Vec<bool> = (ring.x - 2..=ring.right() + 1)
            .map(|x| buffer[(x, ring.y)].style().bg == Some(hover))
            .collect();
        let mut want = vec![true; usize::from(ring.width) + 2];
        want.insert(0, false);
        want.push(false);
        assert_eq!(lit, want, "{column}");
    }
    mouse_at(&mut app, MouseEventKind::Moved, (ring.x - 2, ring.y));
    assert_ne!(app.hover(), Some(HoverTarget::ContextRing));

    let press = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, press, (ring.right(), ring.y));
    assert_eq!(app.dialog(), Some(crate::app::Dialog::Context));
}
