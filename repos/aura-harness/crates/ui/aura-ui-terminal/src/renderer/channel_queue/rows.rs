//! QUEUE's entries as list items of [`QUEUE_ROWS`] rows, laid out as a
//! channel's MEMBERS lays out its members:
//!
//! 1. a `list_row`: the entry's status dot in the icon column (a spinner
//!    while it is under test), its title
//!    in `list_primary` (the branch's last segment: the view has no PR
//!    title), and at the right end, against the row's inset, the code of
//!    the agent that pushed it (`RUS376`, its name `rust-engineer #376`
//!    read as its code by `App::queue_owner`, even for an archived or
//!    unknown agent), the chat's agent link when the app can open that
//!    agent. Nothing covers it when the entry is lit: the entry's actions
//!    are in its right-click menu and its detail, never on the row. A
//!    narrow row drops the code. The title underlines under the pointer
//!    and opens the merge's hover card (`renderer::merge_card`);
//! 2. the branch, a link that opens the entry's details in a modal over
//!    the screen, and at its right end a small arrow button that opens
//!    the entry's PR, else its recorded commit, left out with neither;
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
//! tier. The whole entry takes one fill when lit. Only the dot is
//! colored, and the agent link under the pointer in the accent; the
//! other links underline.

use super::detail::{recorded_pr, PR_PAGE};
use super::QueueLook;
use crate::animation::AURA_WIDTH;
use crate::app::agent_links::AGENT_LINK_SCHEME;
use crate::app::{QueueLink, ENTRY_TITLE, QUEUE_ROWS};
use crate::components::{
    cell_style, detail_row, list_primary, list_row, Button, CellState, StatusDot, StatusIcon,
    ROW_INSET,
};
use crate::design;
use crate::events::{entry_details_url, MergeEntryView, MergeQueueView, MergeStateView};
use crate::renderer::text::display_width;
use crate::Icon;
use crate::Theme;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use std::time::Duration;

/// Where the text of rows 2 to 4 starts: under the title.
const LEAD: usize = ROW_INSET + AURA_WIDTH + 1;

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
pub(super) struct RowLink {
    pub key: QueueLink,
    pub line: usize,
    pub x: usize,
    pub width: usize,
    pub url: String,
}

/// An entry as drawn: its rows, its links, and how long until its time
/// reads differently.
pub(super) struct EntryRows {
    pub lines: Vec<Line<'static>>,
    pub links: Vec<RowLink>,
    pub due: Option<Duration>,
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

/// The first row's right end: the code of the agent that pushed the
/// entry ([`code`]) between blanks, the last the row's inset; else that
/// inset alone. Nothing else ever comes here, lit or not: what can be
/// done to the entry is in its right-click menu.
fn end_of(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    (bg, time): (Option<Color>, Color),
) -> End {
    let fill = bg.map_or_else(Style::default, |bg| Style::default().bg(bg));
    let plain = fill.fg(time);
    let mut end = End {
        spans: Vec::new(),
        width: 0,
        links: Vec::new(),
    };
    if let Some(owner) = super::agents::owner_of(ctx.look.agents, entry) {
        end.push(" ", fill);
        code(ctx, &mut end, (index, owner), plain);
    }
    end.push(" ", fill);
    end
}

/// The agent's code on the first row (`RUS376`, not `rust-engineer
/// #376`, [`super::agents::owner_of`]): the chat's agent link
/// ([`design::agent_link_style`]) when the app can open the agent; else
/// plain.
fn code(
    ctx: &RowCtx<'_>,
    end: &mut End,
    (index, (shown, id)): (usize, (&str, Option<&str>)),
    plain: Style,
) {
    let Some(id) = id else {
        end.push(shown, plain);
        return;
    };
    let key = QueueLink::Entry(index, 0);
    let hovered = ctx.look.hovered_link == Some(key);
    let style = design::agent_link_style(ctx.theme, plain, hovered);
    let url = format!("{AGENT_LINK_SCHEME}{id}");
    end.link(key, shown, style, url);
}

/// The first row's right end ([`end_of`]) when it leaves the title its
/// lead; else nothing, so a narrow row drops the code first.
fn fitting_end(
    ctx: &RowCtx<'_>,
    entry: (usize, &MergeEntryView),
    colors: (Option<Color>, Color),
) -> End {
    let end = end_of(ctx, entry, colors);
    if LEAD + end.width <= ctx.width {
        return end;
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
    let end = fitting_end(ctx, (index, entry), (cell.bg, cell.time));
    let (glyph, color) = super::merge_marker(row_dot(entry), ctx.look.spinner, theme);
    let icon = StatusIcon::new(glyph, color).hosted(ctx.look.icons);
    let room = ctx.width - end.width;
    let mut line = list_row(room, 0, icon, title(entry), cell, None);
    title_link(ctx, (index, entry), &mut line, links);
    line.spans.extend(end.spans);
    links.extend(end.links.into_iter().map(|link| RowLink {
        x: room + link.x,
        ..link
    }));
    line
}

/// The title on row 1, `line` before its end, as the link that opens the
/// entry's hover card (`renderer::merge_card`): underlined under the
/// pointer, its click opening the entry as the row's does.
fn title_link(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    line: &mut Line<'static>,
    links: &mut Vec<RowLink>,
) {
    let id = entry.id.trim();
    let width = super::underline::text_width_at(line, LEAD);
    if id.is_empty() || width == 0 {
        return;
    }
    let key = QueueLink::Entry(index, ENTRY_TITLE);
    if ctx.look.hovered_link == Some(key) {
        super::underline::underline_columns(line, LEAD, width);
    }
    links.push(RowLink {
        key,
        line: 0,
        x: LEAD,
        width,
        url: entry_details_url(id),
    });
}

/// The fewest columns of the branch row 2 keeps beside its arrow; a
/// narrower row drops the arrow.
const MIN_BRANCH: usize = 8;

/// Row 2: the branch, underlined under the pointer, a click opening the
/// entry's details over the screen; then, at the row's end, the arrow
/// that opens its PR or else its branch on GitHub ([`arrow_end`]).
fn branch_row(
    ctx: &RowCtx<'_>,
    (index, entry): (usize, &MergeEntryView),
    state: CellState,
    links: &mut Vec<RowLink>,
) -> Line<'static> {
    let (bg, style) = muted(ctx.theme, state);
    let branch = entry.branch.trim();
    let id = entry.id.trim();
    let key = QueueLink::Entry(index, 1);
    let hovered = !id.is_empty() && ctx.look.hovered_link == Some(key);
    let end = arrow_end(ctx, (index, entry), bg);
    let room = ctx.width - end.width;
    let mut line = detail_row(
        room,
        "",
        branch,
        (bg, design::link_style(style, hovered)),
        ctx.theme,
    );
    if !id.is_empty() {
        let width = line.spans.get(1).map_or(0, Span::width);
        links.push(RowLink {
            key,
            line: 1,
            x: LEAD,
            width,
            url: entry_details_url(id),
        });
    }
    line.spans.extend(end.spans);
    links.extend(end.links.into_iter().map(|link| RowLink {
        line: 1,
        x: room + link.x,
        ..link
    }));
    line
}

/// Row 2's right end: a small square arrow button (`Icon::Launch`) that
/// opens the entry's PR, else its recorded commit
/// ([`MergeQueueView::entry_page`]), lit under the pointer, then the
/// row's inset. Nothing when there is neither page, or when the branch
/// would keep fewer than [`MIN_BRANCH`] columns.
fn arrow_end(ctx: &RowCtx<'_>, (index, entry): (usize, &MergeEntryView), bg: Option<Color>) -> End {
    let mut end = End {
        spans: Vec::new(),
        width: 0,
        links: Vec::new(),
    };
    let Some(url) = ctx.queue.entry_page(entry) else {
        return end;
    };
    let key = QueueLink::Entry(index, 3);
    let button = Button::square(Icon::Launch).with_hover(ctx.look.hovered_link == Some(key));
    if LEAD + MIN_BRANCH + ROW_INSET + button.width() + ROW_INSET > ctx.width {
        return end;
    }
    let fill = bg.map_or_else(Style::default, |bg| Style::default().bg(bg));
    end.add_link(key, button.span(ctx.theme, ctx.look.icons, fill), url);
    end.push(&" ".repeat(ROW_INSET), fill);
    end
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
    // The recorded PR number is history and always shows; it links only
    // when the view carries the PR's verified identity.
    let recorded = entry.pr.as_deref().is_some_and(|pr| !pr.trim().is_empty());
    let label = recorded.then(|| {
        recorded_pr(entry).map_or_else(|| "PR".to_string(), |number| format!("PR {number}"))
    });
    let page = ctx
        .queue
        .entry_page(entry)
        .filter(|page| page.starts_with(PR_PAGE));
    let mut parts: Vec<String> = label.iter().cloned().collect();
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
    if let (Some(url), Some(text)) = (page, label) {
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
            url,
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
    let head = Span::styled(head.to_string(), design::link_style(text.style, true));
    let rest = Span::styled(rest.to_string(), text.style);
    line.spans.splice(1..2, [head, rest]);
}
