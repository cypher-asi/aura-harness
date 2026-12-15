//! Where the content columns go: the Agents, Chat and right columns side
//! by side, and the Record and Sandbox panels stacked in the right one.

use crate::App;
use ratatui::layout::{Constraint, Direction, Layout, Rect};

/// Split `area` into the Agents, Chat and right columns. Only `area`'s
/// width, and how open the hamburger has the right column
/// ([`App::side_column_openness`]), decide where the columns go.
///
/// The Agents column's width never depends on whether the right column
/// is shown: opening or closing the right column only moves the Chat
/// panel's right edge. While it slides, the right column keeps to the
/// right edge and is drawn narrower or wider.
pub(super) fn columns(area: Rect, app: &App) -> (Option<Rect>, Rect, Option<Rect>) {
    let swarm_visible = app.swarm_panel_visible();
    let openness = app.side_column_openness();
    let splits = app.pane_splits();

    let left = swarm_visible.then(|| agents_width(area.width, splits.agents));
    let used = left.map_or(0, |left| left + GUTTER);
    let full = (openness > 0.0).then(|| {
        // What the Agents column and the Chat panel leave over.
        let room = area.width.saturating_sub(used + MIN_CHAT_WIDTH + GUTTER);
        let share = if swarm_visible {
            area.width * 24 / 100
        } else {
            area.width * 35 / 100
        };
        let default = share.max(full_side_tabs_width(app));
        splits
            .right
            .map_or(default.min(room.max(MIN_RIGHT_WIDTH)), |split| {
                dragged(area.width, split).min(room)
            })
    });
    let right = full.and_then(|full| slid_width(full, openness));

    let mut constraints = Vec::with_capacity(3);
    constraints.extend(left.map(Constraint::Length));
    constraints.push(Constraint::Fill(1));
    constraints.extend(right.map(Constraint::Length));
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .spacing(GUTTER)
        .constraints(constraints)
        .split(area);
    let swarm = left.map(|_| chunks[0]);
    let chat = chunks[usize::from(swarm_visible)];
    let right = right.map(|_| chunks[chunks.len() - 1]);
    (swarm, chat, right)
}

/// The right column's width `openness` of the way open, `full` wide when
/// open. A column part way open narrower than [`MIN_SLID_WIDTH`] is not
/// drawn: it has no room inside its borders.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn slid_width(full: u16, openness: f32) -> Option<u16> {
    if openness >= 1.0 {
        return Some(full);
    }
    let width = (f32::from(full) * openness.max(0.0)).round() as u16;
    (width >= MIN_SLID_WIDTH).then_some(width)
}

/// Columns a sliding right column needs to be drawn: its two borders
/// and a cell between them.
const MIN_SLID_WIDTH: u16 = 3;

/// Width of the Agents column in a `width`-wide row. A dragged divider
/// leaves room for the Chat panel and a narrow right column beside it
/// whether or not the right column is shown, so showing it never moves
/// this column.
fn agents_width(width: u16, split: Option<f32>) -> u16 {
    let room = width.saturating_sub(MIN_CHAT_WIDTH + MIN_RIGHT_WIDTH + 2 * GUTTER);
    split.map_or(width * 24 / 100, |split| dragged(width, split).min(room))
}

/// Columns the Chat panel keeps however far the dividers are dragged.
const MIN_CHAT_WIDTH: u16 = 30;

/// Columns the Agents column leaves for the right column, shown or not,
/// so opening it does not push the Agents column's divider.
const MIN_RIGHT_WIDTH: u16 = 20;

/// Narrowest the right column opens by default where the front end draws
/// the title bars, while the Chat panel has the room: wide enough for the
/// side panel's bar to show every label in full. The desktop's tab boxes
/// are as wide as their labels plus a letter each side, at the labels'
/// smaller face, and its icon tabs and buttons are squares about three
/// and a third cells wide: FILES, REPO, TRACE and TASKS beside PROCESSES'
/// and HOST's icons and the `*` and `⤢` buttons take about 40 columns;
/// two more keep them clear of rounding. A divider the user dragged
/// keeps its place.
const HOSTED_FULL_SIDE_TABS_WIDTH: u16 = 42;

/// The narrowest the right column opens by default for the side panel's
/// bar to show its labels in full. The terminal's own bar does that from
/// 36 columns (tight buttons beside four five-column cells), which 24%
/// gives from a 150-column screen, so it keeps its share.
const fn full_side_tabs_width(app: &App) -> u16 {
    if app.host_chrome() {
        HOSTED_FULL_SIDE_TABS_WIDTH
    } else {
        0
    }
}

/// Blank columns between panels side by side. Cells are about twice as
/// tall as they are wide, so one column matches the gap between panels
/// stacked on rows that touch.
const GUTTER: u16 = 1;

/// Rows each panel of the right column keeps when they share it.
const MIN_STACKED_HEIGHT: u16 = 6;

/// The cells a divider dragged to `split` of `total` leaves before it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn dragged(total: u16, split: f32) -> u16 {
    (f32::from(total) * split.clamp(0.0, 1.0)).round() as u16
}

/// Record on top and Sandbox below, halves unless the divider between
/// them was moved; either one takes the whole column when the other is
/// hidden.
pub(super) fn split_right_column(right: Option<Rect>, app: &App) -> (Option<Rect>, Option<Rect>) {
    let Some(area) = right else {
        return (None, None);
    };
    match (app.record_panel_drawn(), app.sandbox_panel_drawn()) {
        (true, true) => {
            let constraints = app.pane_splits().records.map_or(
                [Constraint::Percentage(50), Constraint::Percentage(50)],
                |split| {
                    let keep = MIN_STACKED_HEIGHT.min(area.height / 2);
                    let top = dragged(area.height, split).clamp(keep, area.height - keep);
                    [Constraint::Length(top), Constraint::Fill(1)]
                },
            );
            let halves = Layout::default()
                .direction(Direction::Vertical)
                .constraints(constraints)
                .split(area);
            (Some(halves[0]), Some(halves[1]))
        }
        (true, false) => (Some(area), None),
        (false, true) => (None, Some(area)),
        (false, false) => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_column_narrows_with_the_slide_and_goes_under_three_cells() {
        assert_eq!(slid_width(30, 1.0), Some(30), "open");
        assert_eq!(slid_width(30, 0.5), Some(15), "half way");
        assert_eq!(slid_width(30, 0.1), Some(3), "its borders and a cell");
        assert_eq!(slid_width(30, 0.05), None, "too narrow to draw");
        assert_eq!(slid_width(30, 0.0), None, "closed");
        assert_eq!(slid_width(2, 1.0), Some(2), "open keeps any width");
    }

    #[test]
    fn the_right_column_opens_wide_enough_for_the_side_panels_full_labels() {
        let mut app = App::new();
        let right = |app: &App, width| {
            let (_, _, right) = columns(Rect::new(0, 0, width, 40), app);
            right.map(|right| right.width)
        };
        assert_eq!(right(&app, 150), Some(36), "the terminal keeps 24%");
        app.set_host_chrome(true);
        for width in [150, 160] {
            assert_eq!(
                right(&app, width),
                Some(HOSTED_FULL_SIDE_TABS_WIDTH),
                "the desktop at {width} columns"
            );
        }
        assert_eq!(
            right(&app, 240),
            Some(240 * 24 / 100),
            "wide screens keep 24%"
        );
        let narrow = right(&app, 90).unwrap_or(0);
        assert!(
            narrow < HOSTED_FULL_SIDE_TABS_WIDTH,
            "the Chat panel keeps its room: {narrow}"
        );
    }
}
