//! QUEUE's list: each day's heading (see `day_heading`) and the merges
//! queued that day, four rows each (see `rows`), then, while the session
//! has older merges than it sent, a blank and `N older merges` as its
//! last lines. It runs from the first row under the panel's top border
//! to the rule over the sections docked under it (IN FLIGHT, see
//! `in_flight`, and the target's row, see `target`), with no row kept
//! blank at either end: scrolled to the end, its last line sits on the
//! rule, and the first of the list's rows on screen may show only its
//! lower lines. The desktop gets the lines as one view, its day headings
//! marked so they are painted a single-line row tall.

use super::drawn::Drawn;
use super::rows::{self, RowCtx};
use super::{older_merges, QueueLook, ScreenLinks};
use crate::app::days::{self, DayRow};
use crate::app::{queue_line_of, queue_row_lines, DayList, HoverTarget, QueueLink, QUEUE_ROWS};
use crate::components::CellState;
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView};
use crate::renderer::chrome::{Body, ScrollView, PAD_SIDE};
use crate::renderer::day_heading::day_heading;
use crate::view::{BodyView, ListRow, ListView, PaneView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::text::{Line, Span};
use ratatui::{layout::Rect, style::Style, Frame};
use std::time::{Duration, Instant};

/// The tab the list is, whose scrollbar drags it by row, a day heading
/// or a merge.
const QUEUE_TAB: PaneTab = PaneTab::Side(SidePanelTab::ChannelQueue);

/// The list's tab, in `inner` of the panel bordered by `area`, over the
/// docked target's row, whose buttons are `target_links`.
pub(super) fn render_list(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
    target_links: ScreenLinks,
) {
    let (inner, flight_due) = super::in_flight::draw(frame, (area, inner), theme, (queue, look));
    let body = Body::items(app, (area, inner), QUEUE_ROWS);
    let (entry_links, due) = draw_entries(frame, (area, body), app, theme, (queue, look));
    let mut links = target_links;
    links.extend(entry_links);
    let due = due.into_iter().chain(flight_due).min();
    app.set_channel_queue_marks(links, Vec::new(), due.map(|due| Instant::now() + due));
}

/// How entry `index`, `entry`, is lit: hovered while the pointer is on it
/// or one of its links, or while its right-click menu is open, as a
/// member's row stays lit under its menu.
fn entry_state(app: &App, (index, entry): (usize, &MergeEntryView)) -> CellState {
    let hovered = match app.hover() {
        Some(HoverTarget::ChannelQueueRow(at)) => at == index,
        Some(HoverTarget::ChannelQueueLink(QueueLink::Entry(at, _))) => at == index,
        _ => false,
    };
    let menu = app.queue_menu_entry() == Some(entry.id.trim());
    CellState::of(false, hovered || menu)
}

/// The lines under the last merge while the session has older ones: a
/// blank, then how many, muted, inside the side padding.
fn older_lines(queue: &MergeQueueView, theme: &Theme) -> Vec<Line<'static>> {
    if queue.older == 0 {
        return Vec::new();
    }
    let pad = " ".repeat(usize::from(PAD_SIDE));
    let style = Style::default().fg(theme.colors.muted);
    let note = Line::from(vec![
        Span::raw(pad),
        Span::styled(older_merges(queue.older), style),
    ]);
    vec![Line::default(), note]
}

/// Where the list is scrolled to: the content's line on the top of the
/// rows, the row that line is in, and how many of that row's lines are
/// above the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Scrolled {
    pub top: usize,
    pub start: usize,
    pub skip: usize,
}

/// Where a list of `rows`, with `extra` lines after them, shows when its
/// first row asked for is `first` and `visible` lines fit: from `first`'s
/// top, unless that leaves rows blank under the content's end, in which
/// case from the line that puts the end on the last row.
pub(super) fn scrolled(
    rows: &[DayRow],
    extra: usize,
    (first, visible): (usize, usize),
) -> Scrolled {
    let list_lines = queue_line_of(rows, rows.len());
    let total = list_lines + extra;
    let top = queue_line_of(rows, first).min(total.saturating_sub(visible));
    let start = days::row_at_line(rows, QUEUE_ROWS, (0, top)).unwrap_or(rows.len());
    let skip = top - queue_line_of(rows, start.min(rows.len()));
    Scrolled { top, start, skip }
}

/// Hand the list's `lines` drawn in `rows` to the desktop as one view,
/// covering only the screen rows they took. `first` is the list's first
/// row on screen, of `len`.
fn show_entries(
    app: &mut App,
    (area, rows): (Rect, Rect),
    (lines, first, len): (Vec<Line<'static>>, usize, usize),
) {
    let used = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    if used == 0 {
        return;
    }
    let list = ListView {
        rows: vec![ListRow::Lines(lines)],
        first,
        total: len,
        ..ListView::default()
    };
    app.show_pane_view(PaneView {
        tab: PaneTab::Side(SidePanelTab::ChannelQueue),
        panel: area,
        rows: Rect {
            height: used.min(rows.height),
            ..rows
        },
        pinned: None,
        body: BodyView::List(Box::new(list)),
    });
}

/// Draw the list's rows in `body`, of the panel bordered by `area`, from
/// where it is scrolled to: a day's heading, or a merge's four rows, then
/// the older merges' lines after the last. Returns where the entries'
/// links went and when a time next reads differently.
fn draw_entries(
    frame: &mut Frame,
    (area, body): (Rect, Body),
    app: &mut App,
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) -> (ScreenLinks, Option<Duration>) {
    app.set_channel_queue_rows(Some(body.rows()));
    let list = app.channel_queue_rows();
    let visible = body.visible();
    let older = older_lines(queue, theme);
    let extra = older.len();
    let room = visible.saturating_sub(extra).max(1);
    let first = app.sync_channel_queue_rows(&list, room);
    let at = scrolled(&list, extra, (first, visible));
    app.set_channel_queue_top_line(at.top);
    let ctx = RowCtx {
        queue,
        width: body.width(),
        theme,
        look,
        running: (queue.entries.iter())
            .filter(|entry| entry.state == MergeStateView::Running)
            .count(),
    };
    let mut drawn = Drawn::new(body.rows(), at.skip);
    let end = at.skip + visible;
    let mut line = 0;
    let mut whole = true;
    for (index, &row) in list.iter().enumerate().skip(at.start) {
        if line >= end {
            whole = false;
            break;
        }
        add_row(&mut drawn, app, &ctx, (index, row, line));
        line += queue_row_lines(row);
    }
    if whole {
        drawn.add_lines(older);
    }
    let shown = drawn.finish(visible);
    let view = ScrollView {
        total: queue_line_of(&list, list.len()) + extra,
        visible,
        first: at.top,
    };
    body.draw_tab(frame, app, (QUEUE_TAB, &shown.lines), view, theme);
    app.shape_list_band(body.rows(), shown.heads, None);
    show_entries(
        app,
        (area, body.rows()),
        (shown.lines, at.start, list.len()),
    );
    if whole {
        app.queue_end_reached();
    }
    (shown.links, shown.due)
}

/// Add row `at` of the list, `row`, drawn from line `top` of the
/// content.
fn add_row(drawn: &mut Drawn, app: &App, ctx: &RowCtx<'_>, (at, row, top): (usize, DayRow, usize)) {
    match row {
        DayRow::Day(day) => {
            let open = app.channel_day_open(DayList::Queue, day);
            let hovered = app.hover() == Some(HoverTarget::ChannelQueueDay(at));
            let heading = day_heading(day, open, hovered).with_icons(app.host_icons());
            drawn.add_heading(heading.lines(ctx.width, ctx.theme));
        }
        DayRow::Item(index) => match ctx.queue.entries.get(index) {
            Some(entry) => {
                let state = entry_state(app, (index, entry));
                drawn.add(top, rows::entry_rows(ctx, (index, entry), state));
            }
            None => drawn.add_lines(vec![Line::default(); QUEUE_ROWS]),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    /// A day's heading then three merges: 1 + 3 * 4 = 13 lines.
    fn day_of_three() -> Vec<DayRow> {
        let day = NaiveDate::from_ymd_opt(2026, 9, 16);
        vec![
            DayRow::Day(day),
            DayRow::Item(0),
            DayRow::Item(1),
            DayRow::Item(2),
        ]
    }

    #[test]
    fn the_top_of_the_list_starts_on_the_first_row() {
        let rows = day_of_three();
        let at = scrolled(&rows, 0, (0, 6));
        assert_eq!(
            at,
            Scrolled {
                top: 0,
                start: 0,
                skip: 0
            }
        );
    }

    #[test]
    fn scrolled_past_the_end_the_last_line_sits_on_the_last_row() {
        let rows = day_of_three();
        // The last merge's top is line 9; its four lines and nothing under
        // them fill six rows from line 7, inside the second merge.
        let at = scrolled(&rows, 0, (3, 6));
        assert_eq!(
            at,
            Scrolled {
                top: 7,
                start: 2,
                skip: 2
            }
        );
        // With the older merges' two lines after it, from line 9.
        let at = scrolled(&rows, 2, (3, 6));
        assert_eq!(
            at,
            Scrolled {
                top: 9,
                start: 3,
                skip: 0
            }
        );
    }

    #[test]
    fn a_list_shorter_than_its_rows_starts_at_its_top() {
        let rows = day_of_three();
        let at = scrolled(&rows, 2, (2, 40));
        assert_eq!(
            at,
            Scrolled {
                top: 0,
                start: 0,
                skip: 0
            }
        );
    }
}
