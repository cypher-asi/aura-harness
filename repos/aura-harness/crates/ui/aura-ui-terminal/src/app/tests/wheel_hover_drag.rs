//! The wheel leaves the hover where it is, on every list of the right
//! side and the Record panel; the pointer's own move updates it. And a
//! selection dragged past the top or bottom of a panel's rows scrolls
//! them under it, in every panel whose rows overflow.

use super::wheel_every_list::{app, draw, fill_records, fill_side, List};
use super::*;
use crate::app::{RecordsTab, SidePanelTab};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Position;

/// Every list of the side panel, with and without a channel open, and of
/// the Record panel, filled with more rows than fit.
fn right_panels() -> Vec<(App, List)> {
    let dir = tempfile::tempdir().unwrap();
    let mut lists = Vec::new();
    for channel in [false, true] {
        let icon = SidePanelTab::icon_tab(channel);
        for &tab in SidePanelTab::tabs(channel).iter().chain(icon.as_ref()) {
            let (mut app, _rx) = app(channel);
            let mut list = fill_side(&mut app, tab, dir.path());
            list.name = format!("{} (channel open: {channel})", list.name);
            lists.push((app, list));
        }
    }
    for tab in RecordsTab::ALL {
        let (mut app, _rx) = app(false);
        let list = fill_records(&mut app, tab);
        lists.push((app, list));
    }
    lists
}

fn at(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(kind, column, row));
    draw(app);
}

#[test]
fn the_wheel_leaves_the_hover_and_the_highlight_of_every_right_panel_alone() {
    let mut failed = Vec::new();
    for (mut app, list) in right_panels() {
        draw(&mut app);
        let area = (list.area)(&app).expect("drawn");
        let middle = (area.x + area.width / 2, area.y + area.height / 2);
        at(&mut app, MouseEventKind::Moved, middle);
        let (hover, highlight) = (app.hover(), (list.highlight)(&app));
        for _ in 0..3 {
            at(&mut app, MouseEventKind::ScrollDown, middle);
        }
        if app.hover() != hover {
            failed.push(format!(
                "{}: hover {hover:?} -> {:?}",
                list.name,
                app.hover()
            ));
        }
        if (list.highlight)(&app) != highlight {
            failed.push(format!("{}: the highlight moved", list.name));
        }
        // The pointer's own move takes the hover to what is under it now.
        at(&mut app, MouseEventKind::Moved, middle);
        if app.hover() != app.hover_target(middle.0, middle.1) {
            failed.push(format!(
                "{}: the hover did not follow the pointer",
                list.name
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn the_hover_over_members_stays_on_its_member_until_the_pointer_moves() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _rx) = app(true);
    fill_side(&mut app, SidePanelTab::ChannelMembers, dir.path());
    draw(&mut app);
    let area = app.areas.sandbox.expect("drawn");
    let middle = (area.x + area.width / 2, area.y + area.height / 2);
    at(&mut app, MouseEventKind::Moved, middle);
    let hovered = app.hover();
    assert!(
        matches!(
            hovered,
            Some(HoverTarget::ChannelMemberRow(_) | HoverTarget::ChannelMemberCode(_))
        ),
        "{hovered:?}"
    );
    let selected = app.selected_channel_member();
    at(&mut app, MouseEventKind::ScrollDown, middle);
    assert_eq!(app.hover(), hovered, "rows scrolled under a still pointer");
    assert_eq!(app.selected_channel_member(), selected);
    at(&mut app, MouseEventKind::Moved, middle);
    assert!(
        matches!(
            app.hover(),
            Some(HoverTarget::ChannelMemberRow(_) | HoverTarget::ChannelMemberCode(_))
        ),
        "{:?}",
        app.hover()
    );
    assert_ne!(app.hover(), hovered, "the member now under the pointer");
}

/// TASKS listing a plan of many todos, drawn; and where its rows are.
/// A press on a row there highlights it and opens nothing, so the press
/// starts a selection.
fn tasks() -> (App, ratatui::layout::Rect) {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _rx) = app(false);
    fill_side(&mut app, SidePanelTab::Tasks, dir.path());
    draw(&mut app);
    let rows = app.areas.task_rows.expect("the rows are drawn");
    (app, rows)
}

/// Let the view scroll under the selection, a step and a frame at a
/// time, as ticks do, until it stops or `steps` are taken.
fn scroll_under(app: &mut App, steps: usize) {
    for _ in 0..steps {
        if !app.selection_scrolling() {
            return;
        }
        app.scroll_selection();
        draw(app);
    }
}

/// Whether the cell at `at` is drawn selected.
fn selected_at(app: &mut App, at: Position) -> bool {
    let backend = ratatui::backend::TestBackend::new(140, 30);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let frame = terminal
        .draw(|frame| crate::renderer::render(frame, app, &crate::Theme::cyber()))
        .unwrap();
    frame.buffer[(at.x, at.y)]
        .modifier
        .contains(ratatui::style::Modifier::REVERSED)
}

#[test]
fn a_selection_dragged_past_a_lists_bottom_scrolls_it_and_extends() {
    let (mut app, rows) = tasks();
    // On the first plan's name: the day's header above it folds.
    let start = (rows.x + 8, rows.y + 1);
    at(&mut app, MouseEventKind::Down(MouseButton::Left), start);
    let highlight = app.task_list().selected();
    let below = (rows.x + 2, rows.bottom() + 1);
    at(&mut app, MouseEventKind::Drag(MouseButton::Left), below);
    assert!(app.selection_scrolling(), "held past the bottom");
    scroll_under(&mut app, 3);
    assert!(app.areas.tasks_scroll > 0, "the rows scrolled");
    assert_eq!(app.task_list().selected(), highlight, "no highlight moved");
    let last = Position::new(rows.x + 2, rows.bottom() - 1);
    assert!(
        selected_at(&mut app, last),
        "the rows scrolled in are selected"
    );

    // Released, it stops.
    at(&mut app, MouseEventKind::Up(MouseButton::Left), below);
    assert!(!app.selection_scrolling());
    let scroll = app.areas.tasks_scroll;
    app.scroll_selection();
    draw(&mut app);
    assert_eq!(
        app.areas.tasks_scroll, scroll,
        "nothing scrolls after release"
    );
}

#[test]
fn a_selection_dragged_past_a_lists_top_scrolls_it_back() {
    let (mut app, rows) = tasks();
    let middle = (rows.x + 2, rows.y + rows.height / 2);
    for _ in 0..4 {
        at(&mut app, MouseEventKind::ScrollDown, middle);
    }
    let scrolled = app.areas.tasks_scroll;
    assert!(scrolled > 0);
    at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (rows.x + 2, rows.bottom() - 1),
    );
    let above = (rows.x + 2, rows.y - 1);
    at(&mut app, MouseEventKind::Drag(MouseButton::Left), above);
    assert!(app.selection_scrolling(), "held past the top");
    scroll_under(&mut app, 2);
    assert!(app.areas.tasks_scroll < scrolled, "the rows scrolled back");
    let first = Position::new(rows.x + 2, rows.y);
    assert!(
        selected_at(&mut app, first),
        "the rows scrolled in are selected"
    );

    // Back inside, it stops.
    at(&mut app, MouseEventKind::Drag(MouseButton::Left), middle);
    assert!(!app.selection_scrolling());
}

#[test]
fn a_selection_dragged_past_a_panel_that_fits_does_not_scroll_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _rx) = app(true);
    fill_side(&mut app, SidePanelTab::ChannelInfo, dir.path());
    // It lists no members, so INFO fits however many the channel has.
    draw(&mut app);
    let (rows, first) = app.areas.side_document.expect("INFO is drawn");
    assert_eq!(first, 0);
    // Off the headings, which fold on a press.
    at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (rows.x + 6, rows.y + 1),
    );
    let below = (rows.x + 2, rows.bottom() + 1);
    at(&mut app, MouseEventKind::Drag(MouseButton::Left), below);
    scroll_under(&mut app, 5);
    assert_eq!(app.areas.side_document.map(|(_, first)| first), Some(0));
    assert!(!app.selection_scrolling(), "it stops once it can't scroll");
    assert!(
        app.selection().is_some_and(|s| !s.is_empty()),
        "still selected"
    );
}
