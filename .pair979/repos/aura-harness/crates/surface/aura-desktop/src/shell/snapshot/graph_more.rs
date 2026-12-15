//! A card with more rows than lines on the GRAPH canvas: its last line,
//! `⋯ N more`, begins with the window's own `⋯`, not a system font's.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

use super::fixtures::seed;
use crate::geom::{rgba, Point, Rectangle, Size};
use crate::scene::{Layers, Quad};
use crate::shell::keys::Press;
use crate::shell::refresh::canvas_of;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{FlowKind, FlowLane, FlowNode, TraceNodeStatus, UiCommand};
use aura_ui_terminal::{ChatTab, PaneTab};
use winit::keyboard::NamedKey;

fn node(seq: u64, kind: FlowKind, label: &str) -> FlowNode {
    FlowNode {
        id: format!("a1:{seq}"),
        agent_id: "a1".into(),
        kind,
        label: label.into(),
        status: TraceNodeStatus::Ok,
        seq,
        at_ms: 100 * seq,
        ..FlowNode::default()
    }
}

/// One model call and the fifteen files it read: one card, too many
/// rows for its lines.
fn long_card(h: &mut Stage) {
    let mut nodes = vec![node(1, FlowKind::Model, "sonnet")];
    nodes.extend((2..=16).map(|seq| node(seq, FlowKind::Tool, "read_file")));
    let lane = FlowLane {
        agent_id: "a1".into(),
        name: "Agent01".into(),
        ..FlowLane::default()
    };
    h.apply([UiCommand::FlowLoad {
        agent_id: "a1".into(),
        lanes: vec![lane],
        nodes,
    }]);
}

/// The canvas's quads drawn over its cards, and the pixels of the
/// first cell of card 0's `⋯ N more` line, as the canvas pen snaps a
/// cell.
fn more_line(h: &mut Stage) -> (Vec<Quad>, Rectangle) {
    h.shell.frame(h.now);
    let shell = &h.shell;
    let tab = shell.tabs.front();
    let flow = tab.tui.flow();
    assert_eq!(flow.more_label(0), "⋯ 6 more");
    assert_eq!(flow.last_line_row(0), None, "the last line counts the rest");
    let placed = &flow.layout().cards[0];
    let rect = flow.layout().card_rect(0);
    let (x, y) = (
        rect.x as f32 + 2.0,
        (rect.y + placed.first_row_line() + placed.shown_rows()) as f32,
    );
    let area = tab.tui.flow_canvas().expect("the canvas is on screen");
    let (cell, (pan, zoom)) = (shell.metrics.cell, (flow.pan(), flow.zoom()));
    let snap = |size: f32| (size * 2.0).round() / 2.0;
    let at = Rectangle::new(
        Point::new(
            (f32::from(area.x) * cell.width + (x - pan.0) * cell.width * zoom).round(),
            (f32::from(area.y) * cell.height + (y - pan.1) * cell.height * zoom).round(),
        ),
        Size::new(snap(cell.width * zoom), snap(cell.height * zoom)),
    );
    let canvas = canvas_of(tab, (&shell.tui_theme, shell.palette)).expect("drawn");
    let mut out = Layers::default();
    crate::text::with(|text| {
        canvas.quads(text, shell.metrics, Point::new(0.0, 0.0), &mut out);
    });
    (out.over, at)
}

/// Geist Mono has no `⋯`: a card that wrote its `⋯ 6 more` line whole
/// took it from whichever system font had it, and looked different on
/// each machine.
#[test]
fn a_cards_more_line_begins_with_the_windows_ellipsis() {
    let mut h = stage();
    seed(&mut h);
    let graph = PaneTab::Chat(ChatTab::Graph);
    let tab = h.shell.chrome.spot(graph).expect("the tab is drawn");
    h.drag(tab, tab);
    long_card(&mut h);
    // The head selected, not a hidden row, so the last line counts them.
    h.shell.key_pressed(&Press::of(NamedKey::Home), h.now);

    let (drawn, cell) = more_line(&mut h);
    let muted = rgba(h.shell.palette.muted);
    let mut ellipsis = Vec::new();
    let is_shape = crate::text::with(|text| {
        crate::zui_paint::cells::shape((text, &mut ellipsis), '⋯', cell, (muted, None))
    });
    assert!(is_shape && !ellipsis.is_empty(), "⋯ has a shape");
    for quad in &ellipsis {
        assert!(
            drawn.contains(quad),
            "the line's ⋯ is not the shape: {quad:?}"
        );
    }
}
