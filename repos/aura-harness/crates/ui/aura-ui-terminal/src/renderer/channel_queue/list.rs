//! QUEUE's list: its target's row (see `target`) and the lines under
//! it, then its rows, each day's heading
//! (see `day_heading`) and the merges queued that day, four rows each
//! (see `rows`), then the count of older merges under them, and the
//! merges in flight pinned at the bottom (see `in_flight`).

use super::rows::{self, RowCtx};
use super::{doc_links, head_doc, older_merges, QueueLook, ScreenLinks};
use crate::app::days::DayRow;
use crate::app::{queue_line_of, queue_row_lines, DayList, HoverTarget, QueueLink, QUEUE_ROWS};
use crate::components::CellState;
use crate::events::{MergeQueueView, MergeStateView};
use crate::renderer::chrome::{pad_sides, Body, ScrollView};
use crate::renderer::day_heading::day_heading;
use crate::view::{BodyView, DocView, ListRow, ListView, PaneView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{layout::Rect, style::Style, text::Line, widgets::Paragraph, Frame};
use std::time::{Duration, Instant};

/// The list's tab: the lines above it, the rows, then the count of older
/// merges under them.
pub(super) fn render_list(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) {
    let (inner, flight_due) = super::in_flight::draw(frame, (area, inner), theme, (queue, look));
    let inner = super::target::draw_target(frame, (area, inner), app, theme, queue);
    let head = head_doc(queue, usize::from(pad_sides(inner).width), theme, look);
    let footer = if queue.older > 0 { 2 } else { 0 };
    let room = inner.height.saturating_sub(footer);
    let item = u16::try_from(QUEUE_ROWS).unwrap_or(u16::MAX);
    let head_rows = u16::try_from(head.lines.len())
        .unwrap_or(u16::MAX)
        .min(room.saturating_sub(item));
    let head_area = Rect {
        height: head_rows,
        ..inner
    };
    let list_area = Rect {
        y: inner.y + head_rows,
        height: room - head_rows,
        ..inner
    };
    let mut links = doc_links(&head, pad_sides(head_area), 0);
    let head_due = head.due;
    let shown: Vec<Line> = head.lines.iter().take(head_rows.into()).cloned().collect();
    frame.render_widget(Paragraph::new(shown), pad_sides(head_area));
    if head_area.height > 0 {
        app.document_band(area, head_area);
        app.show_pane_view(PaneView {
            tab: PaneTab::Side(SidePanelTab::ChannelQueue),
            panel: area,
            rows: head_area,
            pinned: None,
            body: BodyView::Document(DocView {
                doc: head.doc,
                first: 0,
            }),
        });
    }
    let (entry_links, due, used) =
        draw_entries(frame, (area, list_area), app, theme, (queue, look));
    links.extend(entry_links);
    // Right under the last entry, a blank row between, in the rows kept
    // for it under a full list.
    let note_y = (list_area.y + used + 1).min(inner.bottom().saturating_sub(1));
    if queue.older > 0 && note_y > list_area.y {
        let note = Rect::new(inner.x, note_y, inner.width, 1);
        let style = Style::default().fg(theme.colors.muted);
        let text = Line::styled(older_merges(queue.older), style);
        frame.render_widget(Paragraph::new(text), pad_sides(note));
    }
    let due = due.into_iter().chain(head_due).chain(flight_due).min();
    app.set_channel_queue_marks(links, Vec::new(), due.map(|due| Instant::now() + due));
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

/// Hand the rows to the desktop, covering only the screen rows they
/// took. The blank under them and "N older merges" stay on the grid.
fn show_entries(
    app: &mut App,
    area: Rect,
    rows: Rect,
    (lines, first, len): (Vec<Line<'static>>, usize, usize),
    used: u16,
) {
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

/// Draw the list's rows in `rows` of the panel bordered by `area`, from
/// the first the list shows: a day's heading, or a merge's four rows.
/// Returns where their links went, when a time next reads differently,
/// and how many screen rows they took.
fn draw_entries(
    frame: &mut Frame,
    (area, rows): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) -> (ScreenLinks, Option<Duration>, u16) {
    let body = Body::items(app, (area, rows), QUEUE_ROWS);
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
    show_entries(app, area, body.rows(), (lines, first, list.len()), used);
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
