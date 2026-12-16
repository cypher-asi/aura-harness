//! Dragging a channel in CHANNELS: the order under the pointer, a click
//! below the threshold, Esc, the edge auto-scroll, and the saved order.
//! Dragging across groups and dragging groups are in `groups`.

mod groups;

use crate::app::{AgentsTab, App, LastSelection, PaneTab};
use crate::events::{ChannelSummary, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

fn channel(id: &str) -> ChannelSummary {
    ChannelSummary {
        id: id.to_string(),
        slug: id.to_string(),
        coordinator_id: format!("co-{id}"),
        ..ChannelSummary::default()
    }
}

/// CHANNELS listing `ids`, its rows from screen row 4, `visible` of them.
fn channels_app(ids: &[&str], visible: u16) -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetChannels(
        ids.iter().map(|id| channel(id)).collect(),
    ));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.set_panel_areas(crate::app::PanelAreas {
        swarm: Some(Rect::new(0, 3, 20, visible + 3)),
        chat: Some(Rect::new(20, 3, 60, visible + 3)),
        ..crate::app::PanelAreas::default()
    });
    app.set_channel_rows_area(Rect::new(1, 4, 18, visible));
    app.set_new_channel_area(Rect::new(1, 4 + visible, 18, 1));
    app
}

fn left(app: &mut App, kind: fn(MouseButton) -> MouseEventKind, row: u16) {
    app.handle_mouse(MouseEvent {
        kind: kind(MouseButton::Left),
        column: 5,
        row,
        modifiers: KeyModifiers::empty(),
    });
}

fn ids(app: &App) -> Vec<&str> {
    app.channels().iter().map(|c| c.id.as_str()).collect()
}

#[test]
fn a_channel_dragged_down_and_up_lands_under_the_pointer() {
    let mut app = channels_app(&["a", "b", "c", "d"], 10);
    let open = app.open_channel().map(|c| c.id.clone());
    left(&mut app, MouseEventKind::Down, 4);
    left(&mut app, MouseEventKind::Drag, 6);
    assert_eq!(ids(&app), ["b", "c", "a", "d"], "a, two rows down");
    assert!(app.list_dragging());
    let hit = app.channel_drag_hit().expect("a drag to draw");
    assert_eq!(hit.dragged, 2..3);
    left(&mut app, MouseEventKind::Up, 6);
    assert!(!app.list_dragging());
    assert_eq!(app.channel_order(), ["b", "c", "a", "d"], "kept");
    assert_eq!(
        app.open_channel().map(|c| c.id.clone()),
        open,
        "nothing opens"
    );

    left(&mut app, MouseEventKind::Down, 7);
    left(&mut app, MouseEventKind::Drag, 4);
    left(&mut app, MouseEventKind::Up, 4);
    assert_eq!(ids(&app), ["d", "b", "c", "a"], "d, up to the top");
}

#[test]
fn a_press_let_go_on_its_row_opens_the_channel_and_moves_nothing() {
    let mut app = channels_app(&["a", "b", "c"], 10);
    left(&mut app, MouseEventKind::Down, 5);
    assert_ne!(
        app.open_channel().map(|c| c.id.as_str()),
        Some("b"),
        "not on press"
    );
    left(&mut app, MouseEventKind::Drag, 5);
    left(&mut app, MouseEventKind::Up, 5);
    assert_eq!(app.open_channel().map(|c| c.id.as_str()), Some("b"));
    assert_eq!(ids(&app), ["a", "b", "c"]);
    assert!(app.channel_order().is_empty(), "no drag, no order saved");
}

#[test]
fn esc_puts_a_dragged_channel_back_and_the_release_does_nothing() {
    let mut app = channels_app(&["a", "b", "c"], 10);
    left(&mut app, MouseEventKind::Down, 4);
    left(&mut app, MouseEventKind::Drag, 6);
    assert_eq!(ids(&app), ["b", "c", "a"]);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::empty()));
    assert_eq!(ids(&app), ["a", "b", "c"]);
    assert!(!app.list_dragging());
    left(&mut app, MouseEventKind::Up, 6);
    assert!(app.channel_order().is_empty());
    assert_ne!(app.open_channel().map(|c| c.id.as_str()), Some("c"));
}

#[test]
fn a_drag_held_below_the_list_scrolls_it_and_carries_the_channel_on() {
    let names: Vec<String> = (0..20).map(|n| format!("c{n:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut app = channels_app(&names, 5);
    left(&mut app, MouseEventKind::Down, 4);
    // Two rows below the five shown: two rows a step.
    left(&mut app, MouseEventKind::Drag, 10);
    assert_eq!(ids(&app)[4], "c00", "to the last row shown");
    for _ in 0..3 {
        app.ticks.reorder_scrolled = Some(Instant::now() - Duration::from_secs(1));
        app.tick();
    }
    assert_eq!(app.channels_scroll(), 6, "three steps of two rows");
    let at = ids(&app).iter().position(|id| *id == "c00").unwrap();
    assert_eq!(at, 10, "carried to the last row shown");
    // Not before the next step is due.
    app.tick();
    assert_eq!(app.channels_scroll(), 6);
}

#[test]
fn the_order_survives_a_restart_and_new_channels_go_last() {
    let mut app = channels_app(&["a", "b", "c"], 10);
    left(&mut app, MouseEventKind::Down, 4);
    left(&mut app, MouseEventKind::Drag, 6);
    left(&mut app, MouseEventKind::Up, 6);
    let saved = app.last_selection();
    assert_eq!(saved.channel_order, ["b", "c", "a"]);

    let dir = tempfile::tempdir().expect("temp dir");
    let path = LastSelection::file_in(dir.path());
    saved.save(&path).expect("temp dir is writable");

    // The next run: the session lists them its own way, with one more.
    let mut next = App::new();
    next.restore_selection(LastSelection::load(&path));
    let listed = ["a", "new", "b", "c"].map(channel).to_vec();
    next.process_command(UiCommand::SetChannels(listed));
    assert_eq!(ids(&next), ["b", "c", "a", "new"]);
    assert_eq!(
        next.channels()[0].slug,
        "b",
        "the channels themselves unchanged"
    );
}
