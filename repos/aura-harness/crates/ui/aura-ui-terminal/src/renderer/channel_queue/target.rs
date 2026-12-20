//! QUEUE's last row, `Merges into main`: the branch the queue lands
//! merges on, how the queue stands, and what can be done to it, docked
//! at the bottom of the panel under a rule, as IN FLIGHT is over it.
//!
//! ```text
//!  ●  fix-parser-rus201                                    RUS201
//! ├─────────────────────────────────────────────────────────────┤
//!  ●  Merges into main  held by COO2 · cargo test failed  broken  ▶  ⌫
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! It is the shared [`ListItem`], so it has a list row's face, inset and
//! icon column, its name in the column the entries' titles and the days'
//! labels start in. `Merges into` is the list's first tier and the
//! branch, `main`, its second (`list_secondary`), as secondary text. Who
//! held the queue and why the target is broken are
//! its muted detail; a broken target turns its icon into the failed dot
//! and says `broken` in the error color before the buttons. At its right
//! end, icon buttons hold the queue (`⏸`) or resume it (`▶`), and clear
//! the history (`⌫`) while there are finished merges; the app asks to
//! confirm the clear. Each is a QUEUE link on its own columns, lit while
//! the pointer is on it.
//!
//! It is a one-row list of its own (`dock`), so the desktop paints it as
//! a list row and hosts its buttons. With no merge, the note on what the
//! queue does is a plain list on top (`render_empty`).

use super::{QueueLook, ScreenLinks};
use crate::app::{QueueLink, CLEAR_HISTORY};
use crate::components::{
    list_secondary, wrap_title, Button, ButtonContent, CellState, StatusDot, StatusIcon, ROW_INSET,
};
use crate::design::{ButtonSize, NAME_COLUMN};
use crate::events::{queue_action_url, MergeQueueView};
use crate::renderer::chrome::{render_divider, Body};
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, Icon, PaneTab, SidePanelTab, Theme};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::{layout::Rect, Frame};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

/// The target's row as drawn on screen row `row`: its line and where its
/// buttons are, with what they open.
pub(super) struct TargetRow {
    pub line: Line<'static>,
    pub links: ScreenLinks,
}

/// What the row is drawn with: how QUEUE looks, the theme, and whether
/// the front end draws icons itself.
#[derive(Clone, Copy)]
pub(super) struct Pen<'a> {
    pub look: QueueLook<'a>,
    pub theme: &'a Theme,
    pub icons: bool,
}

/// `queue`'s row drawn in `row`, unless its target is not known yet.
pub(super) fn target_row(queue: &MergeQueueView, pen: Pen<'_>, row: Rect) -> Option<TargetRow> {
    let target = queue.target.trim();
    if target.is_empty() {
        return None;
    }
    let width = usize::from(row.width);
    let buttons = buttons(queue, pen.look);
    let item = target_item(queue, target, pen.theme);
    let buttons_width = buttons.iter().map(|(b, _)| b.width()).sum::<usize>();
    // The name comes first: `broken` gives way to it in a narrow panel,
    // where the failed dot still says so.
    let room = width.saturating_sub(NAME_COLUMN + item.name.width() + ROW_INSET + buttons_width);
    let broken = broken_label(queue, pen.theme).filter(|label| label.width() <= room);
    let broken_width = broken.as_ref().map_or(0, Span::width);
    let trail = broken_width + buttons_width;
    let mut line = item.line(width.saturating_sub(trail), pen.theme);
    tint_target(&mut line, pen.theme);
    let mut x = width.saturating_sub(trail) + broken_width;
    if let Some(broken) = broken {
        line.spans.push(broken);
    }
    let mut links = Vec::new();
    for (at, (button, url)) in buttons.into_iter().enumerate() {
        let columns = button.width();
        line.spans
            .push(button.span(pen.theme, pen.icons, Style::default()));
        if let (Ok(left), Ok(wide)) = (u16::try_from(x), u16::try_from(columns)) {
            let area = Rect::new(row.x + left, row.y, wide, 1).intersection(row);
            links.push((QueueLink::Line(at), area, url));
        }
        x += columns;
    }
    Some(TargetRow { line, links })
}

/// The item the row lays out: the failed dot when the target is broken,
/// `Merges into <target>`, and who held the queue, the last release of
/// the landing lease by hand and why the target is broken as its detail.
fn target_item(queue: &MergeQueueView, target: &str, theme: &Theme) -> ListItem {
    let icon = if broken_reason(queue).is_some() {
        let dot = StatusDot::Failed;
        StatusIcon::new(dot.glyph(), dot.color(theme))
    } else {
        StatusIcon::new("", theme.colors.muted)
    };
    let held = queue.paused.as_deref().map(|who| format!("held by {who}"));
    let released = queue
        .lease_released
        .as_deref()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned);
    let detail: Vec<String> = held
        .into_iter()
        .chain(released)
        .chain(broken_reason(queue).map(str::to_owned))
        .collect();
    let mut item = ListItem::new(
        CellState::of(false, false),
        icon,
        format!("{MERGES_INTO}{target}"),
    );
    item.detail = (!detail.is_empty()).then(|| detail.join(" · "));
    item
}

/// What the row's name says before the target branch.
const MERGES_INTO: &str = "Merges into ";

/// Set the target branch in `line`'s name apart in the list's second
/// tier, `Merges into ` staying in the first. A name cut before the
/// branch is left as it is.
fn tint_target(line: &mut Line<'static>, theme: &Theme) {
    let found = line.spans.iter().enumerate().find_map(|(at, span)| {
        let branch = span.content.strip_prefix(MERGES_INTO)?;
        (!branch.is_empty()).then(|| (at, span.style, branch.to_owned()))
    });
    let Some((at, style, branch)) = found else {
        return;
    };
    let tinted = style.patch(list_secondary(theme));
    line.spans.splice(
        at..=at,
        [
            Span::styled(MERGES_INTO, style),
            Span::styled(branch, tinted),
        ],
    );
}

/// Why the target is broken, when the queue found it failing its own
/// checks.
fn broken_reason(queue: &MergeQueueView) -> Option<&str> {
    let broken = queue.broken.as_deref()?.trim();
    (!broken.is_empty()).then_some(broken)
}

/// ` broken` in the error color, for a broken target.
fn broken_label(queue: &MergeQueueView, theme: &Theme) -> Option<Span<'static>> {
    broken_reason(queue)?;
    Some(Span::styled(
        " broken",
        Style::default().fg(theme.colors.error),
    ))
}

/// The row's buttons, left to right, with what each opens: hold or
/// resume, then clear while there is history to clear. Each is lit while
/// the pointer is on it.
fn buttons(queue: &MergeQueueView, look: QueueLook<'_>) -> Vec<(Button, String)> {
    let hold = match queue.paused {
        Some(_) => (Icon::Play, queue_action_url("resume", None)),
        None => (Icon::Pause, queue_action_url("hold", None)),
    };
    let clear = queue
        .has_history()
        .then(|| (Icon::TrashCan, queue_action_url(CLEAR_HISTORY, None)));
    std::iter::once(hold)
        .chain(clear)
        .enumerate()
        .map(|(at, (icon, url))| {
            let lit = look.hovered_link == Some(QueueLink::Line(at));
            let button = Button::new(ButtonContent::Icon(icon), ButtonSize::Small);
            (button.with_hover(lit), url)
        })
        .collect()
}

/// The fewest rows of the body the target's section is docked in: its
/// row, the rule above it, and a row left for what goes above.
const DOCK_ROWS: u16 = 3;

/// Dock `queue`'s target row on the last row of `inner`, the body of the
/// panel bordered by `area`, under a rule in the border's color, as
/// IN FLIGHT is docked: a one-row list of its own, so the desktop paints
/// it as a list row and hosts its buttons. Returns the rows left above
/// the rule and where the row's buttons went; `inner` whole and no
/// buttons when the target is not known or the body is too short.
pub(super) fn dock(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    pen: Pen<'_>,
    queue: &MergeQueueView,
) -> (Rect, ScreenLinks) {
    if inner.height < DOCK_ROWS {
        return (inner, Vec::new());
    }
    let row = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..inner
    };
    let Some(head) = target_row(queue, pen, row) else {
        return (inner, Vec::new());
    };
    let rule = row.y - 1;
    render_divider(frame, (area, inner), rule, pen.theme);
    let body = Body::list(app, area, row);
    let list = ListView {
        rows: vec![ListRow::Lines(vec![head.line])],
        total: 1,
        ..ListView::default()
    };
    let tab = PaneTab::Side(SidePanelTab::ChannelQueue);
    body.draw_list(frame, app, (tab, list), pen.theme);
    let left = Rect {
        height: rule - inner.y,
        ..inner
    };
    (left, head.links)
}

/// Draw `queue` with no merge into `inner`, the body of the panel
/// bordered by `area`: the last clear and what the queue does, muted, in
/// the names' column, as a plain list from the top, and the target's row
/// docked at the bottom.
pub(super) fn render_empty(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    pen: Pen<'_>,
    queue: &MergeQueueView,
) {
    let (inner, links) = dock(frame, (area, inner), app, pen, queue);
    let body = Body::list(app, area, inner);
    let (note, due) = note_lines(queue, pen, body.width());
    let rows: Vec<ListRow> = note
        .into_iter()
        .map(|line| ListRow::Lines(vec![line]))
        .collect();
    let list = ListView {
        total: rows.len(),
        rows,
        ..ListView::default()
    };
    let tab = PaneTab::Side(SidePanelTab::ChannelQueue);
    body.draw_list(frame, app, (tab, list), pen.theme);
    let due = due.map(|due| Instant::now() + due);
    app.set_channel_queue_marks(links, Vec::new(), due);
}

/// The note under the target's row while the queue shows no merge,
/// `width` columns wide: when the history was last cleared, then what
/// the queue does; and how long until the clear's time reads otherwise.
pub(super) fn note_lines(
    queue: &MergeQueueView,
    pen: Pen<'_>,
    width: usize,
) -> (Vec<Line<'static>>, Option<Duration>) {
    let columns = width.saturating_sub(NAME_COLUMN + ROW_INSET);
    let (cleared, due) = super::history::cleared(queue, pen.look.now);
    let muted = Style::default().fg(pen.theme.colors.muted);
    let texts = cleared
        .into_iter()
        .chain(std::iter::once(super::history::no_merges(Some(queue))));
    let lines = texts
        .flat_map(|text| wrap_title(&text, columns, usize::MAX))
        .map(|text| {
            let indent = " ".repeat(NAME_COLUMN);
            Line::from(vec![Span::raw(indent), Span::styled(text, muted)])
        })
        .collect();
    (lines, due)
}
