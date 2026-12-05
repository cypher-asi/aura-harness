//! Selecting a panel's text is only drawn over it: a press and a drag in
//! any list of the side and Record panels leave every symbol, the hover
//! and the highlight as they were, and open nothing. A row or a link
//! clicks when the button comes up on the cell it went down on; a
//! heading still folds on the press.

use super::right_panels::{pointer, right_panels, screen, select_cells, symbols};
use super::wheel_every_list::{app, fill_side};
use super::*;
use crate::app::{HoverTarget, SidePanelTab};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

const DOWN: MouseEventKind = MouseEventKind::Down(MouseButton::Left);
const DRAG: MouseEventKind = MouseEventKind::Drag(MouseButton::Left);
const UP: MouseEventKind = MouseEventKind::Up(MouseButton::Left);

/// What a click or a scroll would change: the list's highlight and what
/// is open over the chat.
fn state(app: &App, highlight: fn(&App) -> Option<usize>) -> String {
    format!(
        "highlight {:?}, over the chat {:?}",
        highlight(app),
        app.detail_view()
    )
}

/// Whether any cell of `area` is drawn selected.
fn any_selected(buffer: &Buffer, area: Rect) -> bool {
    (area.top()..area.bottom()).any(|y| {
        (area.left()..area.right()).any(|x| buffer[(x, y)].modifier.contains(Modifier::REVERSED))
    })
}

#[test]
fn selecting_in_any_right_panel_moves_and_opens_nothing() {
    let mut failed = Vec::new();
    for (mut app, list) in right_panels() {
        screen(&mut app);
        let area = (list.area)(&app).expect("drawn");
        let Some((_, from, to)) = select_cells(&app, area) else {
            failed.push(format!("{}: no text to select", list.name));
            continue;
        };
        pointer(&mut app, MouseEventKind::Moved, from);
        let before = symbols(&screen(&mut app), area);
        let was = state(&app, list.highlight);
        let lit = app.hover();

        pointer(&mut app, DOWN, from);
        screen(&mut app);
        pointer(&mut app, DRAG, to);
        let during = screen(&mut app);
        if symbols(&during, area) != before {
            failed.push(format!(
                "{}: the text moved under the selection\nbefore:\n{}\nduring:\n{}",
                list.name,
                before.join("\n"),
                symbols(&during, area).join("\n")
            ));
        }
        if state(&app, list.highlight) != was {
            failed.push(format!(
                "{}: {was} -> {}",
                list.name,
                state(&app, list.highlight)
            ));
        }
        if app.hover() != lit {
            failed.push(format!("{}: lit {lit:?} -> {:?}", list.name, app.hover()));
        }
        if !app.selection().is_some_and(|s| !s.is_empty()) || !any_selected(&during, area) {
            failed.push(format!("{}: nothing drawn selected", list.name));
        }

        pointer(&mut app, UP, to);
        if !app.select.copy_requested {
            failed.push(format!("{}: the selection was not copied", list.name));
        }
        let after = state(&app, list.highlight);
        if after != was {
            failed.push(format!("{}: the release clicked: {after}", list.name));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// QUEUE listing many merges, drawn; and where its panel is.
fn queue() -> (App, Rect) {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _rx) = app(true);
    fill_side(&mut app, SidePanelTab::ChannelQueue, dir.path());
    screen(&mut app);
    let area = app.areas.sandbox.expect("the side panel");
    (app, area)
}

/// The first cell of `area` whose hover is what `is` picks.
fn cell_where(app: &App, area: Rect, is: fn(HoverTarget) -> bool) -> Option<(u16, u16)> {
    (area.top()..area.bottom())
        .flat_map(|y| (area.left() + 3..area.right() - 3).map(move |x| (x, y)))
        .find(|&(x, y)| app.hover_target(x, y).is_some_and(is))
}

#[test]
fn a_queue_merge_opens_when_the_button_comes_up_where_it_went_down() {
    let (mut app, area) = queue();
    let entry = cell_where(&app, area, |hover| {
        matches!(hover, HoverTarget::ChannelQueueRow(_))
    })
    .expect("a merge's row");
    pointer(&mut app, DOWN, entry);
    assert!(
        app.merge_entry_panel().is_none(),
        "nothing opens on the press"
    );
    assert_eq!(app.selected_channel_queue_entry(), 0, "no highlight moves");
    pointer(&mut app, UP, entry);
    assert!(
        app.merge_entry_panel().is_some(),
        "the click opens the merge"
    );
}

#[test]
fn a_queue_day_heading_folds_on_the_press() {
    let (mut app, area) = queue();
    let heading = cell_where(&app, area, |hover| {
        matches!(hover, HoverTarget::ChannelQueueDay(_))
    })
    .expect("the day's heading");
    let is_row = |hover| matches!(hover, HoverTarget::ChannelQueueRow(_));
    assert!(cell_where(&app, area, is_row).is_some());
    pointer(&mut app, DOWN, heading);
    screen(&mut app);
    assert!(
        cell_where(&app, area, is_row).is_none(),
        "the day folded before the button came up"
    );
    pointer(&mut app, UP, heading);
}
