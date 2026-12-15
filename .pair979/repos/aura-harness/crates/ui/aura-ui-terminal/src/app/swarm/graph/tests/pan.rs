//! Panning the graph: the wheel and a drag move the view as they move
//! the GRAPH tab's canvas, freely, wherever the graph fits or not; the
//! view comes home when the graph shows again; and a front end works it
//! through the pointer's canvas, as it works GRAPH's.

use super::app::{draw_sized, pipeline_app, placed_app, slot_of};
use crate::app::swarm::graph::model::SlotFill;
use crate::app::{App, ChatTab, SwarmView};
use crate::canvas::viewport::WHEEL_COLUMNS;
use crossterm::event::{KeyModifiers, MouseEventKind};
use ratatui::layout::Rect;

/// The placed app on the graph, drawn on a screen `size` large.
fn graph_app(size: (u16, u16)) -> App {
    let mut app = placed_app();
    app.set_swarm_view(SwarmView::Graph);
    draw_sized(&mut app, size);
    app
}

fn pan(app: &App) -> (f32, f32) {
    app.swarm.graph.viewport.pan()
}

/// Where the graph was drawn.
fn area(app: &App) -> Rect {
    app.swarm.graph.area().expect("drawn")
}

/// A cell of the graph's area off every slot, from its bottom right.
fn empty_cell(app: &App) -> (u16, u16) {
    let area = area(app);
    (area.x..area.right())
        .rev()
        .flat_map(|x| (area.y..area.bottom()).rev().map(move |y| (x, y)))
        .find(|&(x, y)| app.swarm_slot_at(x, y).is_none())
        .expect("a cell off every slot")
}

#[test]
fn the_wheel_pans_as_on_the_graph_tab_and_past_the_graphs_edges() {
    let mut app = graph_app((240, 90));
    let home = pan(&app);
    let wheel = |app: &mut App, kind, modifiers| app.wheel_swarm(kind, modifiers);
    wheel(&mut app, MouseEventKind::ScrollDown, KeyModifiers::NONE);
    assert_eq!(pan(&app), (home.0, home.1 + 3.0), "three rows a notch");
    wheel(&mut app, MouseEventKind::ScrollUp, KeyModifiers::NONE);
    wheel(&mut app, MouseEventKind::ScrollUp, KeyModifiers::NONE);
    assert_eq!(pan(&app), (home.0, home.1 - 3.0), "past the top");
    wheel(&mut app, MouseEventKind::ScrollDown, KeyModifiers::SHIFT);
    assert_eq!(pan(&app).0, home.0 + WHEEL_COLUMNS, "sideways with Shift");
    wheel(&mut app, MouseEventKind::ScrollLeft, KeyModifiers::NONE);
    wheel(&mut app, MouseEventKind::ScrollLeft, KeyModifiers::NONE);
    assert_eq!(pan(&app).0, home.0 - WHEEL_COLUMNS, "a tilt, past the left");
    draw_sized(&mut app, (240, 90));
    assert_eq!(pan(&app), (home.0 - WHEEL_COLUMNS, home.1 - 3.0), "kept");
}

#[test]
fn a_drag_moves_the_boxes_on_screen_as_far_as_the_pointer() {
    let size = (200, 80);
    let mut app = graph_app(size);
    let before = slot_of(&app, "co");
    let home = pan(&app);
    let (x, y) = empty_cell(&app);
    assert!(app.click_swarm(x, y), "the canvas takes the press");
    assert!(app.drag_swarm(x + 3, y + 2));
    assert!(app.release_swarm());
    assert!(!app.drag_swarm(x + 6, y + 6), "the drag ended");
    assert_eq!(pan(&app), (home.0 - 3.0, home.1 - 2.0));
    assert!(pan(&app).1 < 0.0, "above the graph's top");
    draw_sized(&mut app, size);
    let after = slot_of(&app, "co");
    assert_eq!((after.x, after.y), (before.x + 3, before.y + 2));
}

#[test]
fn the_view_comes_home_when_the_graph_shows_again() {
    let size = (200, 80);
    let mut app = graph_app(size);
    let home = pan(&app);
    app.wheel_swarm(MouseEventKind::ScrollDown, KeyModifiers::NONE);
    draw_sized(&mut app, size);
    assert_ne!(pan(&app), home);
    app.set_swarm_view(SwarmView::List);
    app.set_swarm_view(SwarmView::Graph);
    draw_sized(&mut app, size);
    assert_eq!(pan(&app), home, "back from the list");

    app.wheel_swarm(MouseEventKind::ScrollDown, KeyModifiers::NONE);
    app.show_chat_tab(ChatTab::Chat);
    app.show_chat_tab(ChatTab::Swarm);
    draw_sized(&mut app, size);
    assert_eq!(pan(&app), home, "back from the chat");
}

/// The canvas point in the middle of the cell of slot `id`'s code.
fn on_slot(app: &App, id: &str) -> (f32, f32) {
    let node = app.swarm.tree.nodes.iter().position(|n| n.id == id);
    let graph = &app.swarm.graph;
    let at = (0..graph.layout().slots.len())
        .find(|&at| graph.fill_of(at) == node.map(SlotFill::Node).as_ref())
        .expect("its slot");
    let rect = graph.layout().slots[at].2;
    (f32::from(rect.x) + 4.5, f32::from(rect.y) + 0.5)
}

#[test]
fn the_pointers_canvas_is_the_graph_and_pans_and_clicks_it() {
    let size = (200, 80);
    let mut app = graph_app(size);
    assert_eq!(app.hosted_canvas(), None, "drawn on the grid");
    let canvas = app.pointer_canvas().expect("the graph");
    assert_eq!(canvas.area, area(&app));
    assert_eq!(canvas.clip, [canvas.area], "nothing over it");
    assert_eq!(canvas.zoom, 1.0);
    let home = canvas.pan;

    app.pan_canvas(5.5, -2.0);
    draw_sized(&mut app, size);
    let canvas = app.pointer_canvas().expect("the graph");
    assert_eq!(canvas.pan, (home.0 + 5.0, home.1 - 2.0), "whole cells");

    let (x, y) = on_slot(&app, "r1");
    let (tx, _rx) = tokio::sync::mpsc::channel(64);
    app.link.event_tx = Some(tx);
    assert!(!app.click_canvas_at(-40.0, -40.0), "off every slot");
    assert!(app.click_canvas_at(x, y));
    assert_eq!(app.chat_tab(), ChatTab::Chat, "its chat shows");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("r1"));
    draw_sized(&mut app, size);
    assert_eq!(app.pointer_canvas(), None, "the graph is gone");
}

#[test]
fn a_dialog_over_the_graph_takes_the_pointer_and_is_left_out_of_its_clip() {
    let mut app = pipeline_app();
    let entry = (0..app.swarm.graph.layout().slots.len())
        .find(|&at| matches!(app.swarm.graph.fill_of(at), Some(SlotFill::Entry { .. })))
        .expect("an entry");
    app.open_swarm_slot(entry);
    assert_eq!(app.entry_modal_id(), Some("q1"));
    draw_sized(&mut app, (170, 72));
    assert_eq!(app.pointer_canvas(), None, "the dialog takes the pointer");
    let graph = &app.swarm.graph;
    let whole = area(&app);
    let cells = |rect: &Rect| u32::from(rect.width) * u32::from(rect.height);
    let clipped: u32 = graph.clip().iter().map(cells).sum();
    assert!(clipped < cells(&whole), "the dialog covers some of it");
}
