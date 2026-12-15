//! The card the pointer on the context ring opens: the CONTEXT panel's
//! own lines under a heading and over a `Click to open` hint, in the
//! hover cards' popup above the ring, open while the pointer is on the
//! ring or the card, scrolled by the wheel and opening the panel on a
//! press.

use super::context_panel::app_with_context;
use super::*;
use crate::events::{InstructionFileView, InstructionStatus, UiCommand};
use aura_ui::popup::PopupEdge;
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

/// The CONTEXT panel on screen: where it is, its top border, and its
/// lines `pad` columns in from each border, without trailing blanks or
/// blank lines at either end.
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
    let mut lines: Vec<String> = (y + 1..bottom)
        .map(|cy| text(buffer, cy, x + 1 + pad, right - pad))
        .collect();
    while lines.first().is_some_and(String::is_empty) {
        lines.remove(0);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    Some(Boxed {
        area: Rect::new(x, y, right + 1 - x, bottom + 1 - y),
        top: text(buffer, y, x, right + 1),
        lines,
    })
}

/// Row `y` of `buffer` from column `from` up to `to`, trailing blanks cut.
fn text(buffer: &Buffer, y: u16, from: u16, to: u16) -> String {
    let row: String = (from..to).map(|x| buffer[(x, y)].symbol()).collect();
    row.trim_end().to_string()
}

/// The context card, the frame's one popup: where it is, and its lines
/// from the column past the blank inside its left border up to the blank
/// inside its right one.
struct Card {
    area: Rect,
    lines: Vec<String>,
}

fn popup_card(app: &crate::App, buffer: &Buffer) -> Option<Card> {
    let area = app.overlay().areas().next()?;
    let lines = (area.y + 1..area.bottom() - 1)
        .map(|y| text(buffer, y, area.x + 2, area.right() - 2))
        .collect();
    Some(Card { area, lines })
}

/// The symbol of `buffer` at `(x, y)`.
fn at(buffer: &Buffer, x: u16, y: u16) -> String {
    buffer[(x, y)].symbol().to_string()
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
fn test_the_pointer_on_the_ring_opens_the_standard_popup_of_the_whole_panel() {
    let mut app = app_with_context();
    let ring = hover_ring(&mut app, 170, 30);
    let buffer = buffer_sized(&mut app, 170, 30);
    let card = popup_card(&app, &buffer).expect("the card");
    let screen = card.lines.join("\n");

    assert_eq!(card.area.bottom(), ring.y, "it stands on the ring's row");
    assert_eq!(card.area.right(), ring.right(), "right-aligned with it");
    let (left, right) = (card.area.x, card.area.right() - 1);
    let (top, bottom) = (card.area.y, card.area.bottom() - 1);
    assert_eq!(at(&buffer, left, top), "╭", "the hover cards' frame");
    assert_eq!(at(&buffer, right, bottom), "╯");
    assert_eq!(card.lines[0], "CONTEXT  ◔ 25% of 200k", "the heading");
    assert_eq!(card.lines.last().map(String::as_str), Some("Click to open"));
    assert!(boxed(&buffer, 1).is_none(), "no CONTEXT box of its own");
    assert!(find_cell(&buffer, bottom, "click to open ┘").is_none());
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
    let buffer = buffer_sized(&mut app, 170, 30);
    assert!(popup_card(&app, &buffer).is_none());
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
    let buffer = buffer_sized(&mut app, 170, 40);
    let card = popup_card(&app, &buffer).expect("the card");

    app.open_context_panel();
    let panel = boxed(&buffer_sized(&mut app, 170, 40), 2).expect("the panel");

    assert_eq!(
        card.area.width + 2,
        panel.area.width,
        "the panel's body width"
    );
    let lines = card.lines.len();
    assert_eq!(
        (card.lines[1].as_str(), card.lines[lines - 2].as_str()),
        ("", ""),
        "a blank line under the heading and over the hint"
    );
    assert_eq!(card.lines[2..lines - 2], panel.lines[..], "line for line");
    assert!(
        card.lines.iter().any(|line| line.contains("AGENTS.md")),
        "{:#?}",
        card.lines
    );
    let meta = "◔ 25% of 200k";
    assert!(card.lines[0].contains(meta) && panel.top.contains(meta));
}

#[test]
fn test_the_card_stays_open_under_the_pointer_scrolls_and_opens_the_panel() {
    let mut app = app_with_context();
    let (width, height) = (170, 14);
    let ring = hover_ring(&mut app, width, height);
    let buffer = buffer_sized(&mut app, width, height);
    let card_at = popup_card(&app, &buffer).expect("the card");
    let first = card_at.lines[0].clone();
    let inner_right = card_at.area.right() - 2;
    let thumb =
        (card_at.area.y + 1..card_at.area.bottom() - 1).any(|y| at(&buffer, inner_right, y) == "┃");
    assert!(thumb, "the popup's thumb inside its right border");
    let border = card_at.area.right() - 1;
    let edge =
        (card_at.area.y + 1..card_at.area.bottom() - 1).all(|y| at(&buffer, border, y) == "│");
    assert!(edge, "the border stays the popup's");

    // Onto the card: it stays.
    let inside = (card_at.area.x + 4, card_at.area.y + 2);
    mouse_at(&mut app, MouseEventKind::Moved, (ring.x, ring.y - 1));
    mouse_at(&mut app, MouseEventKind::Moved, inside);
    let buffer = buffer_sized(&mut app, width, height);
    assert_eq!(
        popup_card(&app, &buffer).map(|card| card.area),
        Some(card_at.area)
    );

    // The wheel scrolls its lines, not the chat under it.
    mouse_at(&mut app, MouseEventKind::ScrollDown, inside);
    let buffer = buffer_sized(&mut app, width, height);
    let scrolled = popup_card(&app, &buffer).expect("the card");
    assert_ne!(scrolled.lines[0], first, "{:#?}", scrolled.lines);
    mouse_at(&mut app, MouseEventKind::ScrollUp, inside);
    let buffer = buffer_sized(&mut app, width, height);
    assert_eq!(popup_card(&app, &buffer).expect("the card").lines[0], first);

    // A press on it opens the panel.
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), inside);
    assert_eq!(app.dialog(), Some(crate::app::Dialog::Context));
}

#[test]
fn test_a_front_end_that_draws_rings_gets_a_blank_anchor_and_the_card_as_a_popup() {
    let mut app = app_with_context();
    app.set_host_rings(true);
    app.set_host_icons(true);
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
    let card = popup_card(&app, &buffer).expect("the card, in the grid");
    assert!(card.lines[0].starts_with("CONTEXT"), "{:?}", card.lines[0]);
    assert!(
        card.lines[0].contains("25% of 200k"),
        "the meta: {}",
        card.lines[0]
    );
    assert_eq!(
        at(&buffer, card.area.x, card.area.y),
        PopupEdge::TopLeft.hosted(),
        "the hosted edges the desktop paints as one border"
    );
    assert!(app.context_indicator().expect("the snapshot").hovered);
}
