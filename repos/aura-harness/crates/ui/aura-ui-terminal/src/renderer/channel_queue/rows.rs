//! QUEUE's entries as list items of [`QUEUE_ROWS`] rows, laid out as a
//! channel's MEMBERS lays out its members:
//!
//! 1. a `list_row`: the entry's status dot in the icon column (a spinner
//!    while it is under test), its title
//!    in `list_primary` (the branch's last segment: the view has no PR
//!    title), and at the right end the code of the agent that pushed it,
//!    the chat's agent link when the app can open that agent. While the
//!    entry is lit (highlighted or under the pointer) its actions come
//!    before the code as small buttons (`Button`): ` run next  cancel `,
//!    the one under the pointer lit. A narrow row
//!    drops the code first, then the last actions, so the title keeps
//!    [`MIN_TITLE`] columns; the keys and the detail still have them all;
//! 2. the branch, a link to it on GitHub when the repo is there;
//! 3. its id, which other entries' rows name it by, then its state and
//!    timing: `q855 · queued 3 minutes ago`, `in batch of 3 · 2
//!    min`, `landed 5 minutes ago`, `failed 5 minutes ago · attempt 2`;
//! 4. why it stopped, for a failed or parked entry (its first failing
//!    test, else what happened), cut with `…`; else its PR, a link, and
//!    for an open entry what it waits for (`PR #244 · waits behind q16`,
//!    `being built and tested on the cloud runner`); a landed one
//!    names the commit it became on the target, `landed as 5c896bb4`, and
//!    another finished one without a PR the branch head it was pushed at,
//!    `pushed 0123abcd`. Where it was found and what it overlaps are the
//!    detail's.
//!
//! Rows 2 to 4 are `detail_row`s under the title, in the list's second
//! tier. The whole entry takes one fill when lit. Only the dot is colored, and the agent link
//! under the pointer in the accent; the other links underline, and the
//! buttons take the hover fill.

use super::detail::pr_label;
use super::{QueueLook, ScreenLinks};
use crate::animation::AURA_WIDTH;
use crate::app::agent_links::AGENT_LINK_SCHEME;
use crate::app::{entry_actions, QueueLink, QUEUE_ROWS};
use crate::components::{
    cell_style, detail_row, list_primary, list_row, Button, ButtonContent, CellState, StatusDot,
    StatusIcon, ROW_INSET,
};
use crate::design::ButtonSize;
use crate::events::{queue_action_url, MergeEntryView, MergeQueueView, MergeStateView};
use crate::renderer::text::display_width;
use crate::Theme;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::time::Duration;

/// Where the text of rows 2 to 4 starts: under the title.
const LEAD: usize = ROW_INSET + AURA_WIDTH + 1;

/// The fewest title columns the first row keeps beside the actions; a
/// narrower row leaves the actions to the keys and the detail.
const MIN_TITLE: usize = 8;

/// What every entry is drawn with.
pub(super) struct RowCtx<'a> {
    pub queue: &'a MergeQueueView,
    /// Columns of a row, border to border
    pub width: usize,
    pub theme: &'a Theme,
    pub look: QueueLook<'a>,
    /// How many entries run now: more than one run as a batch
    pub running: usize,
}

/// A link on an entry's rows: which it is, the row and columns it takes
/// from the entry's top left, and what it opens.
struct RowLink {
    key: QueueLink,
    line: usize,
    x: usize,
    width: usize,
    url: String,
}

/// An entry as drawn: its rows, its links, and how long until its time
/// reads differently.
pub(super) struct EntryRows {
    lines: Vec<Line<'static>>,
    links: Vec<RowLink>,
    due: Option<Duration>,
}

/// The entries drawn so far into `rows`: their lines, where their links
/// went on screen, and when the soonest time changes.
pub(super) struct Drawn {
    rows: Rect,
    lines: Vec<Line<'static>>,
    links: ScreenLinks,
    due: Option<Duration>,
}

impl Drawn {
    pub(super) const fn new(rows: Rect) -> Self {
        Self {
            rows,
            lines: Vec::new(),
            links: Vec::new(),
            due: None,
        }
    }

    /// Add `entry`, drawn from row `top` of the list on screen.
    pub(super) fn add(&mut self, top: usize, entry: EntryRows) {
        for link in entry.links {
            let (Ok(y), Ok(x), Ok(width)) = (
                u16::try_from(top + link.line),
                u16::try_from(link.x),
                u16::try_from(link.width),
            ) else {
                continue;
            };
            if y < self.rows.height && width > 0 {
                let area = Rect::new(self.rows.x + x, self.rows.y + y, width, 1);
                self.links.push((link.key, area, link.url));
            }
        }
        if let Some(due) = entry.due {
            self.due = Some(self.due.map_or(due, |soonest| soonest.min(due)));
        }
        self.lines.extend(entry.lines);
    }

    /// Add `lines` with no links, as a day's heading.
    pub(super) fn add_lines(&mut self, lines: Vec<Line<'static>>) {
        self.lines.extend(lines);
    }

    /// The `visible` lines on screen, the links on them and the due time.
    pub(super) fn finish(
        mut self,
        visible: usize,
    ) -> (Vec<Line<'static>>, ScreenLinks, Option<Duration>) {
        self.lines.truncate(visible);
        (self.lines, self.links, self.due)
    }
}

/// Entry `index`'s rows, lit as `state` says.
pub(super) fn entry_rows(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    state: CellState,
) -> EntryRows {
    let mut links = Vec::new();
    let title = title_row(ctx, (index, entry), state, &mut links);
    let branch = branch_row(ctx, (index, entry), state, &mut links);
    let (said, due) = super::timing::state_text(entry, ctx.running, &ctx.look.now);
    let timing = detail_row(ctx.width, "", &said, muted(ctx.theme, state), ctx.theme);
    let last = last_row(ctx, (index, entry), state, &mut links);
    let lines = vec![title, branch, timing, last];
    debug_assert_eq!(lines.len(), QUEUE_ROWS);
    EntryRows { lines, links, due }
}

/// The fill and muted text of rows 2 to 4, lit as `state` says.
fn muted(theme: &Theme, state: CellState) -> (Option<Color>, Style) {
    let cell = cell_style(theme, state, Style::default().fg(theme.colors.muted));
    (cell.bg, cell.text)
}

/// `style`, underlined while `hovered`.
fn underlined(style: Style, hovered: bool) -> Style {
    if hovered {
        style.add_modifier(Modifier::UNDERLINED)
    } else {
        style
    }
}

/// The dot of an entry: a parked one is hollow, as it waits on nothing
/// it can do; else its state's ([`super::detail::state_dot`]).
pub(super) const fn row_dot(entry: &MergeEntryView) -> StatusDot {
    match entry.state {
        MergeStateView::Queued if entry.parked => StatusDot::Off,
        state => super::detail::state_dot(state),
    }
}

/// What an entry is called on its first row: its branch's last segment,
/// else its sha, else its id.
pub(in crate::renderer) fn title(entry: &MergeEntryView) -> &str {
    let branch = entry
        .branch
        .trim()
        .rsplit('/')
        .find(|part| !part.is_empty());
    branch
        .or_else(|| Some(entry.head.trim()).filter(|head| !head.is_empty()))
        .unwrap_or_else(|| entry.id.trim())
}

/// The right end of the first row as it is built: its spans, their
/// columns, and its links by their column from the end's start.
struct End {
    spans: Vec<Span<'static>>,
    width: usize,
    links: Vec<RowLink>,
}

impl End {
    fn push(&mut self, text: &str, style: Style) {
        self.width += display_width(text);
        self.spans.push(Span::styled(text.to_string(), style));
    }

    fn link(&mut self, key: QueueLink, text: &str, style: Style, url: String) {
        self.add_link(key, Span::styled(text.to_string(), style), url);
    }

    /// `span`, a link opening `url`, its whole width taking the pointer.
    fn add_link(&mut self, key: QueueLink, span: Span<'static>, url: String) {
        let width = span.width();
        self.links.push(RowLink {
            key,
            line: 0,
            x: self.width,
            width,
            url,
        });
        self.width += width;
        self.spans.push(span);
    }
}

/// The first row's right end: the entry's first `actions` actions, then
/// its agent's code when `with_code`, a link when the app can open the
/// agent.
fn end_of(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    (bg, time): (Option<Color>, Color),
    (actions, with_code): (usize, bool),
) -> End {
    let fill = bg.map_or_else(Style::default, |bg| Style::default().bg(bg));
    let plain = fill.fg(time);
    let mut end = End {
        spans: Vec::new(),
        width: 0,
        links: Vec::new(),
    };
    let all = entry_actions(entry);
    let shown = &all[..actions.min(all.len())];
    // A button's padding is the blank before it; a code alone keeps one.
    if shown.is_empty() {
        end.push(" ", fill);
    }
    for (at, action) in shown.iter().enumerate() {
        let key = QueueLink::Entry(index, 3 + at);
        let content = ButtonContent::Label(action.short.to_owned());
        let button =
            Button::new(content, ButtonSize::Small).with_hover(ctx.look.hovered_link == Some(key));
        let url = queue_action_url(action.action, Some(entry.id.trim()));
        end.add_link(key, button.span(ctx.theme, false, plain), url);
    }
    let label = entry
        .agent
        .as_deref()
        .filter(|label| !label.trim().is_empty());
    if let Some(label) = label.filter(|_| with_code) {
        if !shown.is_empty() {
            end.push("  ", fill);
        }
        code(ctx, &mut end, (index, label), (plain, fill));
    }
    end.push(" ", fill);
    end
}

/// The agent's code on the first row: the chat's agent link, plain at
/// rest and in the accent, underlined, under the pointer, when the app
/// can open the agent; plain text otherwise.
fn code(
    ctx: &RowCtx<'_>,
    end: &mut End,
    (index, label): (usize, &str),
    (plain, fill): (Style, Style),
) {
    let shown = label.trim();
    let Some(id) = ctx.look.agents.and_then(|ids| ids.get(label)) else {
        end.push(shown, plain);
        return;
    };
    let key = QueueLink::Entry(index, 0);
    let style = if ctx.look.hovered_link == Some(key) {
        fill.fg(ctx.theme.colors.success)
            .add_modifier(Modifier::UNDERLINED)
    } else {
        plain
    };
    end.link(key, shown, style, format!("{AGENT_LINK_SCHEME}{id}"));
}

/// The first row's right end that leaves the title room: while the entry
/// is lit, as many of its actions as fit, with the code if it fits too
/// (more actions before the code); else the code alone, else nothing.
fn fitting_end(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    colors: (Option<Color>, Color),
    lit: bool,
) -> End {
    let actions = if lit { entry_actions(entry).len() } else { 0 };
    let tries = (1..=actions)
        .rev()
        .flat_map(|n| [(n, true), (n, false)])
        .chain([(0, true)]);
    for (n, with_code) in tries {
        let end = end_of(ctx, (index, entry), colors, (n, with_code));
        let room = if n > 0 { LEAD + MIN_TITLE } else { LEAD };
        if room + end.width <= ctx.width {
            return end;
        }
    }
    End {
        spans: Vec::new(),
        width: 0,
        links: Vec::new(),
    }
}

/// Row 1: the dot, the title, then the right end ([`fitting_end`]).
fn title_row(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    state: CellState,
    links: &mut Vec<RowLink>,
) -> Line<'static> {
    let theme = ctx.theme;
    let cell = cell_style(theme, state, list_primary(theme));
    let lit = state != CellState::Normal;
    let end = fitting_end(ctx, (index, entry), (cell.bg, cell.time), lit);
    let (glyph, color) = super::merge_marker(row_dot(entry), ctx.look.spinner, theme);
    let icon = StatusIcon::new(glyph, color);
    let room = ctx.width - end.width;
    let mut line = list_row(room, 0, icon, title(entry), cell, None);
    line.spans.extend(end.spans);
    links.extend(end.links.into_iter().map(|link| RowLink {
        x: room + link.x,
        ..link
    }));
    line
}

/// Row 2: the branch, underlined under the pointer when it opens on
/// GitHub.
fn branch_row(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    state: CellState,
    links: &mut Vec<RowLink>,
) -> Line<'static> {
    let (bg, style) = muted(ctx.theme, state);
    let branch = entry.branch.trim();
    let url = ctx.queue.branch_url(branch);
    let key = QueueLink::Entry(index, 1);
    let hovered = url.is_some() && ctx.look.hovered_link == Some(key);
    let line = detail_row(
        ctx.width,
        "",
        branch,
        (bg, underlined(style, hovered)),
        ctx.theme,
    );
    if let Some(url) = url {
        let width = line.spans.get(1).map_or(0, Span::width);
        links.push(RowLink {
            key,
            line: 1,
            x: LEAD,
            width,
            url,
        });
    }
    line
}

/// Why a failed or parked entry stopped, on one row: its first failing
/// test (and how many more), else what happened; a parked one without a
/// word on it waits for the target.
fn stop_reason(ctx: &RowCtx<'_>, entry: &MergeEntryView) -> Option<String> {
    let detail = entry
        .detail
        .as_deref()
        .map(str::trim)
        .filter(|detail| !detail.is_empty());
    match entry.state {
        MergeStateView::Failed => match entry.failing_tests.as_slice() {
            [] => detail.map(str::to_string),
            [test] => Some(test.clone()),
            [test, more @ ..] => Some(format!("{test} and {} more", more.len())),
        },
        MergeStateView::Queued if entry.parked => Some(detail.map_or_else(
            || {
                let target = ctx.queue.target.trim();
                let target = if target.is_empty() {
                    "the target"
                } else {
                    target
                };
                format!("waits for {target} to be fixed")
            },
            str::to_string,
        )),
        _ => None,
    }
}

/// Row 4: why the entry stopped ([`stop_reason`]); else its PR, a link
/// underlined under the pointer, then what an open entry waits for; a
/// finished entry without a PR says its commit.
fn last_row(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    state: CellState,
    links: &mut Vec<RowLink>,
) -> Line<'static> {
    let (bg, style) = muted(ctx.theme, state);
    if let Some(reason) = stop_reason(ctx, entry) {
        return detail_row(ctx.width, "", &reason, (bg, style), ctx.theme);
    }
    let pr = entry
        .pr
        .as_deref()
        .map(str::trim)
        .filter(|pr| !pr.is_empty());
    let pr_text = pr.map(|pr| format!("PR {}", pr_label(pr)));
    let mut parts: Vec<String> = pr_text.iter().cloned().collect();
    let waiting = live_now(ctx, entry).or_else(|| entry.waiting.clone());
    if let Some(waiting) = waiting.filter(|waiting| !waiting.trim().is_empty()) {
        parts.push(waiting.trim().to_string());
    }
    let head = entry.head.trim();
    let merged = entry
        .merged
        .as_deref()
        .map(str::trim)
        .filter(|sha| !sha.is_empty());
    match merged.filter(|_| entry.state == MergeStateView::Merged) {
        Some(sha) => parts.push(format!("landed as {sha}")),
        None if parts.is_empty() && !head.is_empty() => parts.push(format!("pushed {head}")),
        None => {}
    }
    let mut line = detail_row(ctx.width, "", &parts.join(" · "), (bg, style), ctx.theme);
    if let (Some(pr), Some(text)) = (pr, pr_text) {
        let key = QueueLink::Entry(index, 2);
        let width = line
            .spans
            .get(1)
            .map_or(0, Span::width)
            .min(display_width(&text));
        if ctx.look.hovered_link == Some(key) {
            underline_start(&mut line, width);
        }
        links.push(RowLink {
            key,
            line: 3,
            x: LEAD,
            width,
            url: pr.to_string(),
        });
    }
    line
}

/// What a merge under test does right now, as its live feed last said:
/// its status, else its newest line.
fn live_now(ctx: &RowCtx<'_>, entry: &MergeEntryView) -> Option<String> {
    let live = ctx.queue.live.iter().find(|live| live.id == entry.id)?;
    live.status
        .clone()
        .or_else(|| live.lines.last().map(|line| line.text.clone()))
        .filter(|_| live.running)
}

/// Underline the first `width` columns of a detail row's text.
fn underline_start(line: &mut Line<'static>, width: usize) {
    let Some(text) = line.spans.get(1).cloned() else {
        return;
    };
    let mut used = 0;
    let split = text
        .content
        .char_indices()
        .find(|(_, c)| {
            used += display_width(c.encode_utf8(&mut [0; 4]));
            used > width
        })
        .map_or(text.content.len(), |(at, _)| at);
    let (head, rest) = text.content.split_at(split);
    let head = Span::styled(head.to_string(), underlined(text.style, true));
    let rest = Span::styled(rest.to_string(), text.style);
    line.spans.splice(1..2, [head, rest]);
}
