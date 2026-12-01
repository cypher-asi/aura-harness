//! The QUEUE tab of an open channel's side panel: every merge of the
//! merge queue of the channel's repo, newest first, each a list item of
//! [`QUEUE_ROWS`] rows drawn as MEMBERS draws its members (see `rows`):
//!
//! ```text
//! MERGES INTO  main
//!   ~/code/zode
//!   Hold the queue
//!
//!  ●  queue-agent-links-rus206          RUS206
//!     aura/queue-agent-links-rus206
//!     testing in batch of 3 · 2 min
//!     PR #244 · on GitHub
//!  ●  fix-parser-rus201                 RUS201
//!     aura/fix-parser-rus201
//!     failed 5 minutes ago · attempt 2
//!     parser::escapes
//! 150 older merges
//! ```
//! Above the list, on lines of their own, a section names the branch
//! merges land on with the repo's folder under it, then why the target is
//! broken when the queue found it so (`BROKEN`, with a failed dot), and
//! the queue's hold: who held it and the link that resumes it, else the
//! link that holds it. They are a document, so each stays one grid row
//! tall on the desktop; the list goes through `App::list_items`, so its
//! items are drawn taller there.
//! Under the list, `N older merges` says how many the session has not
//! sent yet; the last entry coming on screen asks for the next page.
//!
//! Enter, or a click on an entry off its links, shows the entry's full
//! detail in place of the list (see `detail`): every fact the list leaves
//! out, the failing tests and their output first, under a `← QUEUE` row
//! that goes back, as Esc does.
//!
//! Times read as people say them (`components::relative_time`). The tab
//! records when the soonest of them next reads differently, and the app
//! redraws then, not every frame.
//!
//! Only the dots are colored, and an agent link under the pointer;
//! nothing is bold. Without a queue, or with nothing in it, a note says
//! where merges come from.

use super::chrome::{pad_sides, Body, ScrollView};
use crate::app::{HoverTarget, Pane, QueueLink, QUEUE_ROWS};
use crate::components::{CellState, Info, InfoDoc, StatusDot, Value};
use crate::events::{queue_action_url, MergeQueueView, MergeStateView};
use crate::view::{BodyView, DocView, ListRow, ListView, PaneView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use chrono::{DateTime, Local};
use ratatui::{layout::Rect, style::Style, text::Line, widgets::Paragraph, Frame};
use std::collections::HashMap;
use std::time::{Duration, Instant};

mod agents;
mod detail;
mod rows;
mod timing;

/// What QUEUE says while no merge has been queued into `target`, the
/// queue's target branch; the branch goes unnamed while unknown.
pub(super) fn no_merges(target: Option<&str>) -> String {
    let into = target
        .map(str::trim)
        .filter(|target| !target.is_empty())
        .map_or_else(
            || "its target branch".to_string(),
            |target| format!("`{target}`"),
        );
    format!(
        "No merges yet. Every push from an agent of this channel lands here and merges into \
         {into} one at a time."
    )
}

/// What QUEUE is drawn for: the time it is, the link and the time under
/// the pointer, and the agents its entries' codes open.
#[derive(Debug, Clone, Copy)]
pub(super) struct QueueLook<'a> {
    pub now: DateTime<Local>,
    pub hovered_link: Option<QueueLink>,
    pub hovered_time: Option<usize>,
    /// The agent each entry's agent label opens, by id; an entry whose
    /// label isn't here shows it plain
    pub agents: Option<&'a HashMap<String, String>>,
}

impl QueueLook<'_> {
    /// Drawn at `now` with nothing under the pointer and no agent links.
    pub(super) const fn at(now: DateTime<Local>) -> Self {
        Self {
            now,
            hovered_link: None,
            hovered_time: None,
            agents: None,
        }
    }
}

/// One of QUEUE's documents (the lines above the list, an empty queue,
/// an entry's detail): its lines, the lines that open something with
/// what they open, the lines with a time, and how long until the soonest
/// time reads differently.
pub(super) struct QueueDoc {
    pub lines: Vec<Line<'static>>,
    pub doc: InfoDoc,
    pub links: Vec<(usize, String)>,
    pub times: Vec<usize>,
    pub due: Option<Duration>,
}

/// Where each link QUEUE drew is on screen, with what it opens.
type ScreenLinks = Vec<(QueueLink, Rect, String)>;

/// What a document's parts add to it as it is built.
struct Marks<'a> {
    look: QueueLook<'a>,
    links: Vec<(usize, String)>,
    times: Vec<usize>,
    due: Option<Duration>,
}

impl<'a> Marks<'a> {
    const fn new(look: QueueLook<'a>) -> Self {
        Self {
            look,
            links: Vec::new(),
            times: Vec::new(),
            due: None,
        }
    }

    /// Whether the pointer is on the next link the document adds.
    fn next_hovered(&self) -> bool {
        self.look.hovered_link == Some(QueueLink::Line(self.links.len()))
    }

    /// Keep `due` if it comes before the soonest time so far.
    fn due_in(&mut self, due: Duration) {
        self.due = Some(self.due.map_or(due, |soonest| soonest.min(due)));
    }

    fn into_doc(self, (lines, doc): (Vec<Line<'static>>, InfoDoc)) -> QueueDoc {
        QueueDoc {
            lines,
            doc,
            links: self.links,
            times: self.times,
            due: self.due,
        }
    }
}

/// Draw the open channel's merge queue into `inner`, the body below the
/// tab bar of the panel bordered by `area`: an entry's detail when one is
/// open, else the list, else what an empty queue says. Records where its
/// links, times and entries went, and when a time next changes. Without
/// an open channel there is nothing to draw.
pub(super) fn render_channel_queue(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    app.set_channel_queue_marks(Vec::new(), Vec::new(), None);
    app.set_channel_queue_rows(None);
    if app.open_channel().is_none() {
        return;
    }
    let agents = agents::targets(app);
    let look = look_now(app, &agents);
    let queue = app.open_channel_queue().cloned();
    let width = usize::from(pad_sides(inner).width);
    if let Some(entry) = app.channel_queue_detail().cloned() {
        let doc = detail::detail_doc(queue.as_ref(), &entry, width, theme, look);
        draw_doc(frame, (area, inner), app, theme, doc);
        return;
    }
    match queue.as_ref().filter(|queue| !queue.entries.is_empty()) {
        Some(queue) => render_list(frame, (area, inner), app, theme, (queue, look)),
        None => {
            let doc = empty_doc(queue.as_ref(), width, theme, look);
            draw_doc(frame, (area, inner), app, theme, doc);
        }
    }
}

/// What QUEUE is drawn for now: the pointer's link or time, and the
/// agents its entries' agent codes open.
fn look_now<'a>(app: &App, agents: &'a HashMap<String, String>) -> QueueLook<'a> {
    QueueLook {
        hovered_link: match app.hover() {
            Some(HoverTarget::ChannelQueueLink(key)) => Some(key),
            _ => None,
        },
        hovered_time: match app.hover() {
            Some(HoverTarget::ChannelQueueTime(at)) => Some(at),
            _ => None,
        },
        agents: Some(agents),
        ..QueueLook::at(Local::now())
    }
}

/// Where document line `line` is on screen, the document drawn in `rows`
/// from line `first`; `None` once it is scrolled out of them.
fn line_area(line: usize, rows: Rect, first: usize) -> Option<Rect> {
    let offset = u16::try_from(line.checked_sub(first)?).ok()?;
    (offset < rows.height).then(|| Rect {
        y: rows.y + offset,
        height: 1,
        ..rows
    })
}

/// Where each link of `doc`, drawn in `rows` from line `first`, is on
/// screen, with what it opens.
fn doc_links(doc: &QueueDoc, rows: Rect, first: usize) -> ScreenLinks {
    doc.links
        .iter()
        .enumerate()
        .filter_map(|(at, (line, url))| {
            let area = line_area(*line, rows, first)?;
            let area = agents::on_value(&doc.lines, *line, url, area);
            Some((QueueLink::Line(at), area, url.clone()))
        })
        .collect()
}

/// Draw `doc` as the whole tab, scrolled by the wheel.
fn draw_doc(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    doc: QueueDoc,
) {
    let body = Body::new(area, inner);
    let first = app.sync_channel_queue_scroll(doc.lines.len(), body.visible());
    app.set_document_rows(Pane::Side, body.rows(), first);
    let rows = pad_sides(body.rows());
    let links = doc_links(&doc, rows, first);
    let times = doc
        .times
        .iter()
        .enumerate()
        .filter_map(|(at, line)| Some((at, line_area(*line, rows, first)?)))
        .collect();
    app.set_channel_queue_marks(links, times, doc.due.map(|due| Instant::now() + due));
    let tab = PaneTab::Side(SidePanelTab::ChannelQueue);
    body.draw_doc(frame, app, (tab, first), (doc.lines, doc.doc), theme);
}

/// The lines above the list, or what an empty queue says, `width`
/// columns wide.
#[cfg(test)]
pub(super) fn queue_lines(
    queue: Option<&MergeQueueView>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let look = QueueLook::at(Local::now());
    match queue.filter(|queue| !queue.entries.is_empty()) {
        Some(queue) => head_doc(queue, width, theme, look).lines,
        None => empty_doc(queue, width, theme, look).lines,
    }
}

/// What QUEUE shows without an entry: its target and hold, then where
/// merges come from.
fn empty_doc(
    queue: Option<&MergeQueueView>,
    width: usize,
    theme: &Theme,
    look: QueueLook<'_>,
) -> QueueDoc {
    let mut marks = Marks::new(look);
    let mut info = Info::new(width, theme).side_panel().wrap_values();
    if let Some(queue) = queue {
        target_section(&mut info, queue);
        hold_lines(&mut info, queue, &mut marks);
        if !queue.target.trim().is_empty() {
            info.blank();
        }
    }
    info.note(&no_merges(queue.map(|queue| queue.target.as_str())));
    marks.into_doc(info.into_parts())
}

/// The lines above the list: the target, BROKEN and the hold, then a
/// blank line before the first entry.
fn head_doc(queue: &MergeQueueView, width: usize, theme: &Theme, look: QueueLook<'_>) -> QueueDoc {
    let mut marks = Marks::new(look);
    let mut info = Info::new(width, theme).side_panel().wrap_values();
    target_section(&mut info, queue);
    hold_lines(&mut info, queue, &mut marks);
    if info.line_count() > 0 {
        info.blank();
    }
    marks.into_doc(info.into_parts())
}

/// `MERGES INTO  main`, then the repo's folder under it and BROKEN;
/// nothing for a queue whose target is not known yet.
fn target_section(info: &mut Info<'_>, queue: &MergeQueueView) {
    let target = queue.target.trim();
    if target.is_empty() {
        return;
    }
    info.section("MERGES INTO", Some(target));
    if !queue.repo.trim().is_empty() {
        info.item(queue.repo.trim(), None);
    }
    broken_section(info, queue);
}

/// Why the target is broken, under a failed dot, when the queue found it
/// failing its own checks.
fn broken_section(info: &mut Info<'_>, queue: &MergeQueueView) {
    let target = queue.target.trim();
    if let Some(broken) = queue.broken.as_deref().filter(|b| !b.trim().is_empty()) {
        info.marked_section(StatusDot::Failed, "BROKEN", Some(target));
        info.text(&format!("{target} is broken: {broken}"), Value::Plain);
    }
}

/// The line under the merges shown while older ones are not: the last
/// entry on screen loads the next page.
fn older_merges(older: u64) -> String {
    match older {
        1 => "1 older merge".to_string(),
        n => format!("{n} older merges"),
    }
}

/// The queue's hold by hand, if one, and the link that holds or resumes
/// it.
fn hold_lines(info: &mut Info<'_>, queue: &MergeQueueView, marks: &mut Marks<'_>) {
    if queue.target.trim().is_empty() {
        return;
    }
    let (action, label) = match queue.paused.as_deref() {
        Some(paused) => {
            info.text(&format!("Held by {paused}"), Value::Plain);
            ("resume", "Resume the queue")
        }
        None => ("hold", "Hold the queue"),
    };
    let hovered = marks.next_hovered();
    let line = info.link(label, hovered);
    marks.links.push((line, queue_action_url(action, None)));
}

/// The list's tab: the lines above it, the entries, then the count of
/// older merges under them.
fn render_list(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) {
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

/// Hand the entries to the desktop, covering only the rows they took.
/// The blank under them and "N older merges" stay on the grid.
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

/// Draw the entries in `rows` of the panel bordered by `area`, from the
/// first the list shows: each its four rows. Returns where their links
/// went, when a time next reads differently, and how many rows they
/// took.
fn draw_entries(
    frame: &mut Frame,
    (area, rows): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    (queue, look): (&MergeQueueView, QueueLook<'_>),
) -> (ScreenLinks, Option<Duration>, u16) {
    let body = Body::items(app, (area, rows), QUEUE_ROWS);
    app.set_channel_queue_rows(Some(body.rows()));
    let len = queue.entries.len();
    // A panel too short for an entry's four rows still shows its title.
    let fit = (body.visible() / QUEUE_ROWS).max(1);
    let first = app.sync_channel_queue_rows(len, fit);
    let ctx = rows::RowCtx {
        queue,
        width: body.width(),
        theme,
        look,
        running: queue
            .entries
            .iter()
            .filter(|entry| entry.state == MergeStateView::Running)
            .count(),
    };
    let mut drawn = rows::Drawn::new(body.rows());
    for (index, entry) in queue.entries.iter().enumerate().skip(first).take(fit + 1) {
        let top = (index - first) * QUEUE_ROWS;
        drawn.add(
            top,
            rows::entry_rows(&ctx, (index, entry), entry_state(app, index)),
        );
    }
    let (lines, links, due) = drawn.finish(body.visible());
    let used = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let view = ScrollView {
        total: len * QUEUE_ROWS,
        visible: body.visible(),
        first: first * QUEUE_ROWS,
    };
    body.draw(frame, lines.clone(), view, theme);
    show_entries(app, area, body.rows(), (lines, first, len), used);
    if first + fit >= len {
        app.queue_end_reached();
    }
    (links, due, used)
}
