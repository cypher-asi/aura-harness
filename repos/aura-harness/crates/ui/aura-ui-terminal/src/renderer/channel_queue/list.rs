//! QUEUE's list: its target's row (see `target`), then its rows right
//! under it, each day's heading (see `day_heading`) and the merges
//! queued that day, four rows each (see `rows`), then the count of older
//! merges under them, and the merges in flight pinned at the bottom (see
//! `in_flight`). The target's row leads the rows' band
//! (`App::list_items_led`) and the desktop gets both as one view.

use super::rows::{self, RowCtx};
use super::target::{self, Pen, TargetRow};
use super::{older_merges, QueueLook, ScreenLinks};
use crate::app::days::DayRow;
use crate::app::{queue_line_of, queue_row_lines, DayList, HoverTarget, QueueLink, QUEUE_ROWS};
use crate::components::CellState;
use crate::events::{MergeQueueView, MergeStateView};
use crate::renderer::chrome::{pad_sides, Body, ScrollView};
use crate::renderer::day_heading::day_heading;
use crate::view::{draw_lines, BodyView, ListRow, ListView, PaneView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{layout::Rect, style::Style, text::Line, widgets::Paragraph, Frame};
use std::time::{Duration, Instant};

/// The target's row on its screen row, which leads the list.
type Head = Option<(Rect, TargetRow)>;

/// The list's tab: the target's row, the rows under it, then the count
/// of older merges under them.
pub(super) fn render_list(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) {
    let (inner, flight_due) = super::in_flight::draw(frame, (area, inner), theme, (queue, look));
    let footer = if queue.older > 0 { 2 } else { 0 };
    let room = Rect {
        height: inner.height.saturating_sub(footer),
        ..inner
    };
    let (head, body) = lead(app, (area, room), theme, (queue, look));
    let mut links = head
        .as_ref()
        .map(|(_, head)| head.links.clone())
        .unwrap_or_default();
    let (entry_links, due, used) =
        draw_entries(frame, (area, body), app, theme, (queue, look, head));
    links.extend(entry_links);
    // Right under the last entry, a blank row between, in the rows kept
    // for it under a full list.
    let rows = body.rows();
    let note_y = (rows.y + used + 1).min(inner.bottom().saturating_sub(1));
    if queue.older > 0 && note_y > rows.y {
        let note = Rect::new(inner.x, note_y, inner.width, 1);
        let style = Style::default().fg(theme.colors.muted);
        let text = Line::styled(older_merges(queue.older), style);
        frame.render_widget(Paragraph::new(text), pad_sides(note));
    }
    let due = due.into_iter().chain(flight_due).min();
    app.set_channel_queue_marks(links, Vec::new(), due.map(|due| Instant::now() + due));
}

/// The target's row with the screen row it goes on, and the body of the
/// list's rows under it, in `room` of the panel bordered by `area`. With
/// no known target, or no room for the row and one under it, the list's
/// body alone.
fn lead(
    app: &mut App,
    (area, room): (Rect, Rect),
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) -> (Head, Body) {
    let pen = Pen {
        look,
        theme,
        icons: app.host_icons(),
    };
    let row = Rect { height: 1, ..room };
    let head = (room.height > 1)
        .then(|| target::target_row(queue, pen, row))
        .flatten();
    let item_rows = u16::try_from(QUEUE_ROWS).unwrap_or(1);
    match head {
        Some(head) => {
            let rows = app.list_items_led(area, room, item_rows);
            (Some((row, head)), Body::new(area, rows))
        }
        None => (None, Body::items(app, (area, room), QUEUE_ROWS)),
    }
}

/// How entry `index` is lit: hovered while the pointer is on it or one of
/// its links.
fn entry_state(app: &App, index: usize) -> CellState {
    let hovered = match app.hover() {
        Some(HoverTarget::ChannelQueueRow(at)) => at == index,
        Some(HoverTarget::ChannelQueueLink(QueueLink::Entry(at, _))) => at == index,
        _ => false,
    };
    CellState::of(false, hovered)
}

/// Hand the target's row and the list's rows in `rows` to the desktop
/// as one view, covering only the screen rows they took: the target's
/// row leads the band the rows are in. The blank under them and "N older
/// merges" stay on the grid.
fn show_entries(
    app: &mut App,
    (area, rows): (Rect, Rect),
    (lines, first, len): (Vec<Line<'static>>, usize, usize),
    (head, used): (Option<(Rect, Line<'static>)>, u16),
) {
    let head_rows = u16::from(head.is_some());
    if used + head_rows == 0 {
        return;
    }
    let top = head.as_ref().map_or(rows, |(row, _)| *row);
    let mut list_rows: Vec<ListRow> = head
        .map(|(_, line)| ListRow::Lines(vec![line]))
        .into_iter()
        .collect();
    list_rows.push(ListRow::Lines(lines));
    let list = ListView {
        rows: list_rows,
        first,
        total: len,
        ..ListView::default()
    };
    app.show_pane_view(PaneView {
        tab: PaneTab::Side(SidePanelTab::ChannelQueue),
        panel: area,
        rows: Rect {
            height: head_rows + used.min(rows.height),
            ..top
        },
        pinned: None,
        body: BodyView::List(Box::new(list)),
    });
}

/// Draw the target's row `head`, when there is one, then the list's rows
/// in `body`, of the panel bordered by `area`, from the first the list
/// shows: a day's heading, or a merge's four rows. Returns where the
/// entries' links went, when a time next reads differently, and how many
/// screen rows the entries took.
fn draw_entries(
    frame: &mut Frame,
    (area, body): (Rect, Body),
    app: &mut App,
    theme: &Theme,
    (queue, look, head): (&MergeQueueView, QueueLook<'_>, Head),
) -> (ScreenLinks, Option<Duration>, u16) {
    let head = head.map(|(row, head)| {
        draw_lines(frame.buffer_mut(), row, std::slice::from_ref(&head.line));
        (row, head.line)
    });
    app.set_channel_queue_rows(Some(body.rows()));
    let list = app.channel_queue_rows();
    let first = app.sync_channel_queue_rows(&list, body.visible());
    let ctx = RowCtx {
        queue,
        width: body.width(),
        theme,
        look,
        running: (queue.entries.iter())
            .filter(|entry| entry.state == MergeStateView::Running)
            .count(),
    };
    let mut drawn = rows::Drawn::new(body.rows());
    let (mut top, mut last) = (0, first);
    for (at, &row) in list.iter().enumerate().skip(first) {
        if top >= body.visible() {
            break;
        }
        add_row(&mut drawn, app, &ctx, (at, row, top));
        top += queue_row_lines(row);
        last = at;
    }
    let (lines, links, due) = drawn.finish(body.visible());
    let used = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let view = ScrollView {
        total: queue_line_of(&list, list.len()),
        visible: body.visible(),
        first: queue_line_of(&list, first),
    };
    body.draw(frame, &lines, view, theme);
    let shown = (lines, first, list.len());
    show_entries(app, (area, body.rows()), shown, (head, used));
    if last + 1 >= list.len() {
        app.queue_end_reached();
    }
    (links, due, used)
}

/// Add row `at` of the list, `row`, drawn from screen row `top`.
fn add_row(
    drawn: &mut rows::Drawn,
    app: &App,
    ctx: &RowCtx<'_>,
    (at, row, top): (usize, DayRow, usize),
) {
    match row {
        DayRow::Day(day) => {
            let open = app.channel_day_open(DayList::Queue, day);
            let hovered = app.hover() == Some(HoverTarget::ChannelQueueDay(at));
            let heading = day_heading(day, open, hovered).with_icons(app.host_icons());
            drawn.add_lines(heading.lines(ctx.width, ctx.theme));
        }
        DayRow::Item(index) => match ctx.queue.entries.get(index) {
            Some(entry) => {
                let state = entry_state(app, index);
                drawn.add(top, rows::entry_rows(ctx, (index, entry), state));
            }
            None => drawn.add_lines(vec![Line::default(); QUEUE_ROWS]),
        },
    }
}
