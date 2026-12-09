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

/// `app` at approval `level`, drawn 170 wide, and the footer's row.
fn at_level(app: &mut crate::App, level: crate::ApprovalLevel) -> (ratatui::buffer::Buffer, u16) {
    app.process_command(UiCommand::SetApproval(level));
    let buffer = render_buffer(app, 170);
    let footer = buffer.area.height - 1;
    (buffer, footer)
}

/// The text of `columns` of `row`.
fn text_of(buffer: &ratatui::buffer::Buffer, row: u16, columns: std::ops::Range<u16>) -> String {
    columns.map(|x| buffer[(x, row)].symbol()).collect()
}

#[test]
fn test_the_approval_level_is_a_text_button_a_column_either_side() {
    let mut app = app_with_ring();
    app.set_host_icons(true);
    let (buffer, footer) = at_level(&mut app, crate::ApprovalLevel::Yolo);
    let button = app.areas.approval_button.expect("the approval button");
    assert_eq!(button.y, footer);
    assert_eq!(text_of(&buffer, footer, button.x..button.right()), " YOLO ");
    let run: Vec<(u16, u16)> = marked(&buffer, footer)
        .into_iter()
        .filter(|&(x, _)| x < button.right())
        .collect();
    let want: Vec<(u16, u16)> = (button.x..button.right()).map(|x| (x, 6)).collect();
    assert_eq!(run, want, "one text button over its padded columns");

    let (buffer, footer) = at_level(&mut app, crate::ApprovalLevel::Strict);
    let button = app.areas.approval_button.expect("the approval button");
    let label = text_of(&buffer, footer, button.x..button.right());
    assert_eq!(label, " STRICT ", "the label follows the level");

    let (buffer, footer) = at_level(&mut app, crate::ApprovalLevel::Xyolo);
    let button = app.areas.approval_button.expect("the approval button");
    let label = text_of(&buffer, footer, button.x..button.right());
    assert_eq!(label, " xYOLO ", "lowercase x, only on screen");
}

#[test]
fn test_the_approval_button_lights_under_the_pointer_and_opens_its_dropdown() {
    let mut app = app_with_ring();
    let (_, footer) = at_level(&mut app, crate::ApprovalLevel::Ask);
    let button = app.areas.approval_button.expect("the approval button");
    let hover = test_theme().colors.surface_hover;
    mouse_at(&mut app, MouseEventKind::Moved, (button.x, footer));
    assert_eq!(app.hover(), Some(HoverTarget::ApprovalButton));
    let buffer = render_buffer(&mut app, 170);
    let lit: Vec<bool> = (button.x..=button.right())
        .map(|x| buffer[(x, footer)].style().bg == Some(hover))
        .collect();
    let mut want = vec![true; usize::from(button.width)];
    want.push(false);
    assert_eq!(lit, want);

    let press = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, press, (button.x + 1, footer));
    let rows = render_rows(&mut app, 170);
    let menu = rows[..usize::from(footer)].join("\n");
    for row in ["YOLO", "xYOLO", "ASK  current", "STRICT"] {
        assert!(menu.contains(&format!("│  {row}")), "{row}:\n{menu}");
    }
    let ask = rows
        .iter()
        .position(|r| r.contains("ASK  current"))
        .unwrap();
    assert!(
        ask < usize::from(footer),
        "the dropdown opens above the footer"
    );
}
