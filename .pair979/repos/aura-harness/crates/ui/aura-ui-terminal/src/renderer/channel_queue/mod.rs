//! The QUEUE tab of an open channel's side panel: every merge of the
//! merge queue of the channel's repo, newest first, under a foldable
//! heading for each day they were queued on (see `day_heading`), each a
//! list item of [`QUEUE_ROWS`](crate::app::QUEUE_ROWS) rows drawn as
//! MEMBERS draws its members (see `rows` and `list`):
//!
//! ```text
//!  ▾  TODAY
//!  ●  queue-agent-links-rus206          RUS206
//!     aura/queue-agent-links-rus206
//!     q16 · in batch of 3 · 2 min
//!     PR #244 · harness: testing with nextest
//!  ●  fix-parser-rus201                 RUS201
//!     aura/fix-parser-rus201
//!     q15 · failed 5 minutes ago · attempt 2
//!     parser::escapes
//!
//!   150 older merges
//! ───────────────────────────────────────────────
//!   IN FLIGHT  1 testing · 1 waiting
//!   ◐ queue-agent-links-rus206   2 min · ~9 min left
//!     build    ████░░░░░░░░░░░░░░░░ compiling aura-app
//! ───────────────────────────────────────────────
//!     Merges into main                          ⏸  ⌫
//! ```
//! The list runs from the body's first row, the first day's heading, to
//! the rule over the sections docked under it, with no row kept blank at
//! either end (see `list`). Under its last merge, `N older merges` says
//! how many the session has not sent yet; the last row coming on screen
//! asks for the next page. A click on a day's heading folds or opens the
//! day.
//!
//! Docked under the list, each under a rule in the panel's border color:
//! `IN FLIGHT` (see `in_flight`) has a bar for each merge waiting or
//! running, and a running merge's last row says what it does now, as its
//! live feed said last; `MergeLive` commands bring the feed between whole
//! queues. On the panel's last row, `Merges into main` names the branch
//! merges land on (see `target`): a list row whose detail says who held
//! the queue and why the target is broken, with a failed dot and `broken`
//! when it is, and icon buttons at its right end that hold or resume the
//! queue and clear its history.
//!
//! A click on an entry off its links opens it in full in a panel over
//! the chat (see `detail`, drawn by `renderer::detail::merge_entry`):
//! every fact the list leaves out, the failing tests and their output
//! first, a merge waiting or running its run as it happens (see `feed`),
//! and the run's output. A merge under test is marked by the spinner in
//! place of its dot, as a working member is.
//!
//! Times read as people say them (`components::relative_time`). The tab
//! records when the soonest of them next reads differently, and the app
//! redraws then, not every frame.
//!
//! Only the dots are colored, and an agent link under the pointer;
//! nothing is bold. With nothing in it, a note on top says where merges
//! come from, over the docked target's row; without a known target the
//! note alone.

use super::chrome::{pad_sides, Body};
use crate::app::agent_links::agent_link_id;
use crate::app::{HoverTarget, Pane, QueueLink};
use crate::components::{Info, InfoDoc, StatusDot, Value};
use crate::events::{MergeEntryView, MergeQueueView, RunOutputView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use chrono::{DateTime, Local};
use ratatui::{layout::Rect, text::Line, Frame};
use std::collections::HashMap;
use std::time::{Duration, Instant};

mod agents;
mod buttons;
mod card;
mod detail;
mod drawn;
mod feed;
mod history;
pub(super) mod in_flight;
mod list;
mod modal;
mod rows;
mod target;
mod timing;
mod underline;

pub(super) use card::{card_lines as merge_card_lines, MergeCard};
pub(super) use detail::state_dot;
pub(super) use feed::live_section;
pub(super) use rows::title;

/// What QUEUE is drawn for: the time it is, the link and the time under
/// the pointer, and the agents its entries' codes open.
#[derive(Debug, Clone, Copy)]
pub(super) struct QueueLook<'a> {
    pub now: DateTime<Local>,
    pub hovered_link: Option<QueueLink>,
    pub hovered_time: Option<usize>,
    /// The agent that pushed it, by entry id ([`agents::targets`]): the
    /// code it is shown by and the agent it opens; an entry not here
    /// shows its label plain
    pub agents: Option<&'a HashMap<String, agents::QueueAgent>>,
    /// The spinner's frame a merge under test shows for its dot; `None`
    /// draws the dot
    pub spinner: Option<&'static str>,
    /// Whether the front end draws icons itself
    pub icons: bool,
}

impl QueueLook<'_> {
    /// Drawn at `now` with nothing under the pointer and no agent links.
    pub(super) const fn at(now: DateTime<Local>) -> Self {
        Self {
            now,
            hovered_link: None,
            hovered_time: None,
            agents: None,
            spinner: None,
            icons: false,
        }
    }
}

/// The marker of a merge whose dot is `dot`: `spinner`, muted as a
/// working member's, for one under test (`Busy`), else the dot.
pub(super) fn merge_marker(
    dot: StatusDot,
    spinner: Option<&'static str>,
    theme: &Theme,
) -> (&'static str, ratatui::style::Color) {
    match spinner.filter(|_| dot == StatusDot::Busy) {
        Some(spinner) => (spinner, theme.colors.muted),
        None => (dot.glyph(), dot.color(theme)),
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
    /// The lines of `links` that are buttons, which take the pointer
    /// only on their own columns
    pub buttons: Vec<usize>,
    pub times: Vec<usize>,
    pub due: Option<Duration>,
    /// For a merge in full, the first line of its run's output to show
    /// under the document; `None` when it has none. The output's
    /// `OUTPUT` heading is then the document's last line.
    pub output_from: Option<usize>,
}

/// Where each link QUEUE drew is on screen, with what it opens.
type ScreenLinks = Vec<(QueueLink, Rect, String)>;

/// What a document's parts add to it as it is built.
struct Marks<'a> {
    look: QueueLook<'a>,
    /// What its buttons are drawn in
    theme: &'a Theme,
    links: Vec<(usize, String)>,
    buttons: Vec<usize>,
    times: Vec<usize>,
    due: Option<Duration>,
}

impl<'a> Marks<'a> {
    const fn new(look: QueueLook<'a>, theme: &'a Theme) -> Self {
        Self {
            look,
            theme,
            links: Vec::new(),
            buttons: Vec::new(),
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
            buttons: self.buttons,
            times: self.times,
            due: self.due,
            output_from: None,
        }
    }
}

/// Draw the open channel's merge queue into `inner`, the body below the
/// tab bar of the panel bordered by `area`: the list, else what an empty
/// queue says. Records where its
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
    let pen = target::Pen {
        look,
        theme,
        icons: app.host_icons(),
    };
    match queue.as_ref().filter(|queue| !queue.entries.is_empty()) {
        Some(queue) => {
            let (inner, links) = target::dock(frame, (area, inner), app, pen, queue);
            list::render_list(frame, (area, inner), app, theme, (queue, look), links);
        }
        None => match queue
            .as_ref()
            .filter(|queue| !queue.target.trim().is_empty())
        {
            Some(queue) => target::render_empty(frame, (area, inner), app, pen, queue),
            None => {
                let doc = empty_doc(queue.as_ref(), width, theme, look);
                draw_doc(frame, (area, inner), app, theme, doc);
            }
        },
    }
}

/// What QUEUE is drawn for now: the pointer's link or time, and the
/// agents its entries' agent codes open.
fn look_now<'a>(app: &App, agents: &'a HashMap<String, agents::QueueAgent>) -> QueueLook<'a> {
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
        spinner: Some(app.spinner_char()),
        icons: app.host_icons(),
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
    link_areas(doc, |line| line_area(line, rows, first))
        .into_iter()
        .map(|(at, area, url)| (QueueLink::Line(at), area, url))
        .collect()
}

/// Each link of `doc` on screen by its place among them, where it is
/// (its line's row, `area_of` it, narrowed to its last span for a button
/// or an agent's link) and what it opens.
pub(super) fn link_areas(
    doc: &QueueDoc,
    area_of: impl Fn(usize) -> Option<Rect>,
) -> Vec<(usize, Rect, String)> {
    doc.links
        .iter()
        .enumerate()
        .filter_map(|(at, (line, url))| {
            let area = area_of(*line)?;
            let narrow = doc.buttons.contains(line) || agent_link_id(url).is_some();
            let area = agents::on_last_span(&doc.lines, *line, narrow, area);
            Some((at, area, url.clone()))
        })
        .collect()
}

/// `entry` of `queue` in full for the panel over the chat, `width`
/// columns wide, with `output` its run's and the panel's link or time
/// under the pointer lit.
pub(super) fn entry_doc(
    app: &App,
    (queue, entry): (Option<&MergeQueueView>, &MergeEntryView),
    output: Option<&RunOutputView>,
    width: usize,
    theme: &Theme,
) -> QueueDoc {
    let agents = agents::targets(app);
    let (hovered_link, hovered_time) = match app.hover() {
        Some(HoverTarget::MergeEntryLink(at)) => (Some(QueueLink::Line(at)), None),
        Some(HoverTarget::MergeEntryTime(at)) => (None, Some(at)),
        _ => (None, None),
    };
    let look = QueueLook {
        hovered_link,
        hovered_time,
        agents: Some(&agents),
        ..QueueLook::at(Local::now())
    };
    detail::detail_doc((queue, entry), output, width, theme, look)
}

/// The entry the details modal shows, for the modal, `width` columns
/// wide, its link under the pointer lit; `None` once its queue no longer
/// has it.
pub(in crate::renderer) fn entry_modal_doc(
    app: &App,
    width: usize,
    theme: &Theme,
) -> Option<QueueDoc> {
    let entry = app.entry_modal_entry()?;
    let queue = app.open_channel_queue()?;
    let agents = agents::targets(app);
    let look = QueueLook {
        hovered_link: app.entry_modal_hovered().map(QueueLink::Line),
        agents: Some(&agents),
        icons: app.host_icons(),
        ..QueueLook::at(Local::now())
    };
    Some(modal::modal_doc((queue, entry), width, theme, look))
}

/// Draw `doc` as the whole tab, scrolled by the wheel.
fn draw_doc(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
    doc: QueueDoc,
) {
    let body = Body::document(app, area, inner);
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

/// What QUEUE says besides its list, `width` columns wide: the target's
/// row, then the note an empty queue has; the note alone without a known
/// target.
#[cfg(test)]
pub(super) fn queue_lines(
    queue: Option<&MergeQueueView>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let look = QueueLook::at(Local::now());
    let pen = target::Pen {
        look,
        theme,
        icons: false,
    };
    let row = Rect::new(0, 0, u16::try_from(width).unwrap_or(u16::MAX), 1);
    let head = queue.and_then(|queue| target::target_row(queue, pen, row));
    let Some(head) = head else {
        return empty_doc(queue, width, theme, look).lines;
    };
    let mut lines = vec![head.line];
    if let Some(queue) = queue.filter(|queue| queue.entries.is_empty()) {
        lines.extend(target::note_lines(queue, pen, width).0);
    }
    lines
}

/// What QUEUE says while it does not know its target: where merges come
/// from.
fn empty_doc(
    queue: Option<&MergeQueueView>,
    width: usize,
    theme: &Theme,
    look: QueueLook<'_>,
) -> QueueDoc {
    let marks = Marks::new(look, theme);
    let mut info = doc_info(width, theme);
    info.note(&history::no_merges(queue));
    marks.into_doc(info.into_parts())
}

/// A QUEUE document `width` columns wide: in the side panel's gray, long
/// values wrapped, its sections headed as the lists' are.
fn doc_info(width: usize, theme: &Theme) -> Info<'_> {
    Info::new(width, theme)
        .side_panel()
        .wrap_values()
        .list_headings()
}

/// Why the target is broken, under a failed dot, when the queue found it
/// failing its own checks.
fn broken_section(info: &mut Info<'_>, queue: &MergeQueueView) {
    let target = queue.target.trim();
    if target.is_empty() {
        return;
    }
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
