//! The Kernel panel's INBOX tab: the threads of mail between the agents
//! of the run on screen.
//!
//! ```text
//!  ● ▾ Review parser changes (3)   Lead ↔ scout  12:04
//!        Lead → scout   Please check the tokenizer…  12:01
//!      ↩ scout → Lead   Found two issues: …          12:03
//!    ▸ Benchmark run (1)           Lead → bench  11:50
//! ```
//!
//! A thread row is the unread dot in the accent color (or a space), the
//! fold arrow, the subject and its muted message count, with the
//! participants and the time of its newest message muted at the right.
//! The messages of an unfolded thread follow it, indented, as
//! `from → to`, a preview and the time each was sent.

use super::chrome::{Body, ScrollView};
use super::markdown::{parse_content_segments, render_markdown, ContentSegment};
use super::side_list::{name_style, render_empty, Lit, Tone};
use super::text::display_width;
use crate::app::ThreadView;
use crate::app::{DetailView, HoverTarget, InboxRow, MenuTarget};
use crate::components::{cell_style, truncate_record_info, CellState, CodeBlock};
use crate::events::MailView;
use crate::{App, Theme};
use ratatui::style::Style;
use ratatui::text::Span;
use ratatui::{layout::Rect, text::Line, Frame};

/// Columns before a thread's subject: ` ● ▾ `.
const THREAD_PREFIX: usize = 5;

/// Columns before a message's names: the thread prefix, two more of
/// indent, then the reply marker or two spaces.
const MESSAGE_INDENT: &str = "     ";

/// The fewest subject columns a thread row keeps before it drops its
/// participants.
const MIN_SUBJECT: usize = 8;

/// The fewest preview columns a message row draws; fewer drop it.
const MIN_PREVIEW: usize = 4;

/// Columns before an unfolded message's text.
const BODY_INDENT: usize = 2;

/// Draw the inbox rows into `inner`, the body below the tab bar of the
/// panel bordered by `area`.
pub(super) fn render_inbox(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    if app.inbox_rows().is_empty() {
        render_empty(frame, inner, "No messages between agents yet.", theme);
        return;
    }

    let body = Body::list(app, area, inner);
    let visible = body.visible();
    let scroll = app.sync_inbox_scroll(visible);
    let hovered = match app.hover() {
        Some(HoverTarget::InboxRow(index)) => Some(index),
        _ => None,
    };
    let menu_open = matches!(
        app.context_menu().map(|menu| &menu.target),
        Some(MenuTarget::Thread(_))
    );
    let lit = Lit::new(hovered, (app.selected_inbox_row(), menu_open));
    let shown = match app.detail_view() {
        Some(DetailView::Thread(view)) => Some(view.thread_id.as_str()),
        _ => None,
    };
    let width = body.width();
    let lines: Vec<Line> = app
        .inbox_rows()
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .map(|(i, row)| {
            let open = matches!(row, InboxRow::Thread { .. }) && shown == Some(row.thread_id());
            inbox_line(row, width, lit.state(i, open), theme)
        })
        .collect();
    let view = ScrollView {
        total: app.inbox_rows().len(),
        visible,
        first: scroll,
    };
    app.set_inbox_rows_area(body.rows(), scroll);
    body.draw(frame, lines, view, theme);
}

/// The styles of one row's pieces, on the row's fill.
struct RowStyles {
    fill: Style,
    text: Style,
    muted: Style,
    accent: Style,
}

impl RowStyles {
    /// The styles of a row in `state` whose main text is `text`: the
    /// selection turns every piece its text color, as members rows do.
    fn of(theme: &Theme, state: CellState, text: Style) -> Self {
        let cell = cell_style(theme, state, text);
        let fill = cell
            .bg
            .map_or_else(Style::default, |bg| Style::default().bg(bg));
        let on_row = |color| {
            if state == CellState::Selected {
                theme.colors.on_selection
            } else {
                color
            }
        };
        Self {
            fill,
            text: fill.patch(cell.text),
            muted: fill.fg(on_row(theme.colors.muted)),
            accent: fill.fg(on_row(theme.colors.success)),
        }
    }
}

fn inbox_line(row: &InboxRow, width: usize, state: CellState, theme: &Theme) -> Line<'static> {
    match row {
        InboxRow::Thread {
            subject,
            count,
            participants,
            last_ms,
            unread,
            expanded,
            ..
        } => {
            let text = name_style(Tone::Active, theme);
            let thread = ThreadRow {
                subject,
                count: *count,
                participants,
                time: clock(*last_ms),
                unread: *unread,
                expanded: *expanded,
            };
            thread_row_line(&thread, width, &RowStyles::of(theme, state, text))
        }
        InboxRow::Message {
            from_name,
            to_name,
            preview,
            sent_ms,
            reply,
            ..
        } => {
            let message = MessageRow {
                names: format!("{from_name} → {to_name}"),
                preview,
                time: clock(*sent_ms),
                reply: *reply,
            };
            let text = name_style(Tone::Active, theme);
            message_row_line(&message, width, &RowStyles::of(theme, state, text))
        }
    }
}

/// What a thread row shows.
struct ThreadRow<'a> {
    subject: &'a str,
    count: usize,
    participants: &'a str,
    time: String,
    unread: bool,
    expanded: bool,
}

/// ` ● ▾ subject (3)      Lead ↔ scout  12:04 `, `width` columns wide.
/// The subject is cut to fit; a row too narrow for the participants
/// beside at least [`MIN_SUBJECT`] subject columns keeps only the time.
fn thread_row_line(row: &ThreadRow<'_>, width: usize, styles: &RowStyles) -> Line<'static> {
    let dot = if row.unread { "●" } else { " " };
    let arrow = if row.expanded { '▾' } else { '▸' };
    let count = format!(" ({})", row.count);
    let fixed = THREAD_PREFIX + display_width(&count) + 2;
    let end = [
        format!("{}  {} ", row.participants, row.time),
        format!("{} ", row.time),
    ]
    .into_iter()
    .find(|end| width >= fixed + MIN_SUBJECT + display_width(end))
    .unwrap_or_default();
    let room = width.saturating_sub(fixed + display_width(&end)).max(1);
    let subject = truncate_record_info(row.subject, room);
    let used = THREAD_PREFIX + display_width(&subject) + display_width(&count);
    let padding = width.saturating_sub(used + display_width(&end));
    Line::from(vec![
        Span::styled(" ", styles.fill),
        Span::styled(dot, styles.accent),
        Span::styled(format!(" {arrow} "), styles.muted),
        Span::styled(subject, styles.text),
        Span::styled(count, styles.muted),
        Span::styled(" ".repeat(padding), styles.fill),
        Span::styled(end, styles.muted),
    ])
}

/// What a message row of an unfolded thread shows.
struct MessageRow<'a> {
    names: String,
    preview: &'a str,
    time: String,
    reply: bool,
}

/// `     ↩ scout → Lead   Found two issues: …   12:03 `, `width` columns
/// wide. The names are cut first to leave the time; the preview takes
/// what is left, and is dropped below [`MIN_PREVIEW`] columns.
fn message_row_line(row: &MessageRow<'_>, width: usize, styles: &RowStyles) -> Line<'static> {
    let marker = if row.reply { "↩ " } else { "  " };
    let indent = display_width(MESSAGE_INDENT) + display_width(marker);
    let end = format!("  {} ", row.time);
    let names_room = width.saturating_sub(indent + display_width(&end)).max(1);
    let names = truncate_record_info(&row.names, names_room);
    let rest = width.saturating_sub(indent + display_width(&names) + display_width(&end));
    let preview = rest
        .checked_sub(3)
        .filter(|room| *room >= MIN_PREVIEW)
        .map(|room| truncate_record_info(row.preview, room))
        .filter(|preview| !preview.is_empty())
        .map(|preview| format!("   {preview}"))
        .unwrap_or_default();
    let padding = rest.saturating_sub(display_width(&preview));
    Line::from(vec![
        Span::styled(MESSAGE_INDENT, styles.fill),
        Span::styled(marker, styles.muted),
        Span::styled(names, styles.muted),
        Span::styled(preview, styles.text),
        Span::styled(" ".repeat(padding), styles.fill),
        Span::styled(end, styles.muted),
    ])
}

/// Every line of the thread view, and the source line of each message's
/// header with the message's id.
///
/// ```text
/// ▸ Lead → scout · 12:01   Please check the tokenizer…
/// ▾ scout → Lead · 12:03 · reply
///   Found two issues:
/// ```
///
/// A folded message is its header and a preview on one line cut to
/// `width`; an unfolded one is its header and its text as markdown,
/// word-wrapped and indented two columns. One blank line parts messages,
/// the layout `App::open_thread` scrolls by.
pub(super) fn thread_lines(
    app: &App,
    view: &ThreadView,
    width: u16,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<(usize, u64)>) {
    let width = usize::from(width);
    let mut lines = Vec::new();
    let mut headers = Vec::new();
    for (index, mail) in app.thread_messages(&view.thread_id).into_iter().enumerate() {
        if index > 0 {
            lines.push(Line::default());
        }
        headers.push((lines.len(), mail.id));
        let unfolded = view.unfolded.contains(&mail.id);
        let selected = view.selected == Some(mail.id);
        lines.push(message_header(mail, unfolded, selected, width, theme));
        if unfolded {
            lines.extend(message_body(&mail.text, width, theme));
        }
    }
    (lines, headers)
}

/// How many rows [`message_body`] takes at `width` columns. A `width` of
/// 0 leaves the body unwrapped, for a view that has not been drawn yet.
/// Line breaks do not depend on `theme`; it only styles the spans.
pub(crate) fn thread_body_line_count(text: &str, width: usize, theme: &Theme) -> usize {
    message_body(text, width, theme).len()
}

/// Columns a fenced block may take when the view's width is not known yet,
/// so its frame follows the code instead of wrapping to one column.
const UNWRAPPED_CODE: usize = 10_000;

/// `text` as markdown that fits `width`, each row indented [`BODY_INDENT`]
/// columns. Bold, code and lists are drawn the way a chat reply is, and
/// long lines break on words, so the detail view's hard wrap leaves them
/// whole.
fn message_body(text: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    // No columns to spare, or the width is not known yet: `render_markdown`
    // treats 0 as unbounded and leaves each line whole.
    let room = width.saturating_sub(BODY_INDENT);
    let base = crate::components::chat_content(theme);
    let mut lines = Vec::new();
    for segment in parse_content_segments(text) {
        match segment {
            ContentSegment::Text(text) => {
                lines.extend(render_markdown(&text, room, base, theme));
            }
            ContentSegment::CodeBlock { language, code } => {
                let code_width = if room == 0 { UNWRAPPED_CODE } else { room };
                lines.extend(CodeBlock::new(language, code).render(theme, code_width));
            }
        }
    }
    let indent = " ".repeat(BODY_INDENT);
    for line in &mut lines {
        line.spans.insert(0, Span::raw(indent.clone()));
    }
    lines
}

/// `▾ from → to · HH:MM · reply`, highlighted when `selected`, and a
/// muted preview after it when folded, all cut to `width`.
fn message_header(
    mail: &MailView,
    unfolded: bool,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let arrow = if unfolded { '▾' } else { '▸' };
    let reply = if mail.reply { " · reply" } else { "" };
    let header = format!(
        "{arrow} {} → {} · {}{reply}",
        mail.from_name,
        mail.to_name,
        clock(mail.sent_ms)
    );
    let header = truncate_record_info(&header, width);
    let style = if selected {
        crate::components::as_content(
            theme,
            Style::default()
                .fg(theme.colors.on_selection)
                .bg(theme.colors.selection),
        )
    } else {
        crate::components::chat_content(theme)
    };
    let room = width.saturating_sub(display_width(&header) + 3);
    let mut spans = vec![Span::styled(header, style)];
    if !unfolded && room > 0 {
        let preview = truncate_record_info(&mail.text, room);
        if !preview.is_empty() {
            spans.push(Span::raw("   "));
            spans.push(Span::styled(
                preview,
                crate::components::list_secondary(theme),
            ));
        }
    }
    Line::from(spans)
}

/// `HH:MM` of `ms`, Unix milliseconds, in local time.
fn clock(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
