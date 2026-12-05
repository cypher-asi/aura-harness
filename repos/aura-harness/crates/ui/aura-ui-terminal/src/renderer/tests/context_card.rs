//! The card the pointer on the context ring opens: the CONTEXT panel's
//! own lines in a popup above the ring, open while the pointer is on the
//! ring or the card, scrolled by the wheel and opening the panel on a
//! press.

use super::context_panel::app_with_context;
use super::*;
use crate::events::{InstructionFileView, InstructionStatus, UiCommand};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// The frame drawn on a screen `width` by `height`.
fn buffer_sized(app: &mut crate::App, width: u16, height: u16) -> Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &test_theme()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The box titled CONTEXT on screen: where it is, its top border, and
/// its lines `pad` columns in from each border, without trailing blanks
/// or blank lines at either end.
struct Boxed {
    area: Rect,
    top: String,
    lines: Vec<String>,
}

fn boxed(buffer: &Buffer, pad: u16) -> Option<Boxed> {
    let (y, x) = (0..buffer.area.height)
        .find_map(|y| find_cell(buffer, y, "┌ CONTEXT ").map(|(x, _)| (y, x)))?;
    let right = (x + 1..buffer.area.width).find(|&cx| buffer[(cx, y)].symbol() == "┐")?;
    let bottom = (y + 1..buffer.area.height).find(|&cy| buffer[(x, cy)].symbol() == "└")?;
    let text = |cy: u16, from: u16, to: u16| -> String {
        (from..to).map(|cx| buffer[(cx, cy)].symbol()).collect()
    };
    let mut lines: Vec<String> = (y + 1..bottom)
        .map(|cy| text(cy, x + 1 + pad, right - pad).trim_end().to_string())
        .collect();
    while lines.first().is_some_and(String::is_empty) {
        lines.remove(0);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    Some(Boxed {
        area: Rect::new(x, y, right + 1 - x, bottom + 1 - y),
        top: text(y, x, right + 1),
        lines,
    })
}

/// `app` with its pointer moved onto the ring, as drawn `width` by
/// `height`; the ring's area.
fn hover_ring(app: &mut crate::App, width: u16, height: u16) -> Rect {
    buffer_sized(app, width, height);
    let ring = app.context_ring_area().expect("the ring's area");
    mouse_at(app, MouseEventKind::Moved, (ring.x + 2, ring.y));
    ring
}

#[test]
fn test_the_pointer_on_the_ring_opens_a_card_of_the_whole_panel() {
    let mut app = app_with_context();
    let ring = hover_ring(&mut app, 170, 30);
    let buffer = buffer_sized(&mut app, 170, 30);
    let card = boxed(&buffer, 1).expect("the card");
    let screen = card.lines.join("\n");

    assert_eq!(card.area.bottom(), ring.y, "it stands on the ring's row");
    assert_eq!(card.area.right(), ring.right(), "right-aligned with it");
    assert!(card.top.contains("◔ 25% of 200k"), "the meta: {}", card.top);
    assert!(find_cell(&buffer, card.area.bottom() - 1, "click to open ┘").is_some());
    assert!(
        screen.contains("50.0k of 200k tokens, as the model counted them"),
        "{screen}"
    );
    for (part, tokens, share) in [
        ("System prompt", "3.0k", "1.5%"),
        ("Tools", "8.0k", "4.0%"),
        ("MCP tools", "1.0k", "0.5%"),
        ("Subagents", "500", "0.2%"),
        ("Messages", "37.5k", "18.7%"),
        ("Free space", "150k", "75.0%"),
    ] {
        let row = card.lines.iter().find(|line| line.contains(part));
        assert!(
            row.is_some_and(|row| row.contains(tokens) && row.contains(share)),
            "{part}: {row:?}\n{screen}"
        );
    }

    // It goes with the pointer, past the column either side of the ring.
    mouse_at(&mut app, MouseEventKind::Moved, (ring.x - 2, ring.y));
    assert!(boxed(&buffer_sized(&mut app, 170, 30), 1).is_none());
}

#[test]
fn test_the_card_shows_what_the_panel_shows() {
    let mut app = app_with_context();
    app.process_command(UiCommand::SetInstructions(vec![InstructionFileView {
        path: "~/repo/AGENTS.md".to_string(),
        bytes: 2_000,
        globs: None,
        status: InstructionStatus::Included,
    }]));
    hover_ring(&mut app, 170, 40);
    let card = boxed(&buffer_sized(&mut app, 170, 40), 1).expect("the card");

    app.open_context_panel();
    let panel = boxed(&buffer_sized(&mut app, 170, 40), 2).expect("the panel");

    assert_eq!(
        card.area.width + 2,
        panel.area.width,
        "the panel's body width"
    );
    assert_eq!(card.lines, panel.lines, "line for line");
    assert!(
        card.lines.iter().any(|line| line.contains("AGENTS.md")),
        "{:#?}",
        card.lines
    );
    let meta = "◔ 25% of 200k";
    assert!(card.top.contains(meta) && panel.top.contains(meta));
}

#[test]
fn test_the_card_stays_open_under_the_pointer_scrolls_and_opens_the_panel() {
    let mut app = app_with_context();
    let (width, height) = (170, 14);
    let ring = hover_ring(&mut app, width, height);
    let buffer = buffer_sized(&mut app, width, height);
    let card = boxed(&buffer, 1).expect("the card");
    let first = card.lines[0].clone();
    let right = card.area.right() - 1;
    let thumb =
        (card.area.y + 1..card.area.bottom() - 1).any(|y| buffer[(right, y)].symbol() == "┃");
    assert!(thumb, "a scrollbar on its right border: {:#?}", card.lines);

    // Onto the card: it stays.
    let inside = (card.area.x + 4, card.area.y + 2);
    mouse_at(&mut app, MouseEventKind::Moved, (ring.x, ring.y - 1));
    mouse_at(&mut app, MouseEventKind::Moved, inside);
    let still = boxed(&buffer_sized(&mut app, width, height), 1);
    assert_eq!(still.map(|card| card.area), Some(card.area));

    // The wheel scrolls its lines, not the chat under it.
    mouse_at(&mut app, MouseEventKind::ScrollDown, inside);
    let scrolled = boxed(&buffer_sized(&mut app, width, height), 1).expect("the card");
    assert_ne!(scrolled.lines[0], first, "{:#?}", scrolled.lines);
    mouse_at(&mut app, MouseEventKind::ScrollUp, inside);
    let back = boxed(&buffer_sized(&mut app, width, height), 1).expect("the card");
    assert_eq!(back.lines[0], first);

    // A press on it opens the panel.
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), inside);
    assert_eq!(app.dialog(), Some(crate::app::Dialog::Context));
}

#[test]
fn test_a_front_end_that_draws_rings_gets_a_blank_anchor_and_the_card_as_a_popup() {
    let mut app = app_with_context();
    app.set_host_rings(true);
    let buffer = buffer_sized(&mut app, 170, 30);
    let ring = app.context_ring_area().expect("the ring's area");
    let cells: String = (ring.x..ring.right())
        .map(|x| buffer[(x, ring.y)].symbol())
        .collect();
    assert_eq!(cells, " ".repeat(usize::from(ring.width)));
    let shown = app.context_indicator().expect("the snapshot");
    assert_eq!((shown.percent, shown.share.as_str()), (Some(25), "25%"));
    assert!(!shown.hovered);

    mouse_at(&mut app, MouseEventKind::Moved, (ring.x, ring.y));
    let buffer = buffer_sized(&mut app, 170, 30);
    let card = boxed(&buffer, 1).expect("the card, in the grid");
    assert!(card.top.contains("25% of 200k"), "the meta: {}", card.top);
    assert!(app.overlay().areas().any(|area| area == card.area));
    assert!(app.context_indicator().expect("the snapshot").hovered);
}
