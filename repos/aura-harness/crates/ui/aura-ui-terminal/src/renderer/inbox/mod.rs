//! The Kernel panel's INBOX tab: the threads of mail between the agents
//! of the run on screen.
//!
//! ```text
//!  ● Review parser changes (3)   Lead ↔ scout  12:04
//!      Lead → scout   Please check the tokenizer…  12:01
//!    ↩ scout → Lead   Found two issues: …          12:03
//!    Benchmark run (1)           Lead → bench  11:50
//! ```
//!
//! A thread row is the unread dot in the accent color (or a space), the
//! subject and its muted message count, with the participants and the
//! time of its newest message muted at the right. It has no fold
//! chevron: a click opens the thread over the chat, and only the row's
//! menu folds it. The messages of an unfolded thread follow it, under
//! its subject, as `from → to`, a preview and the time each was sent.

use super::chrome::Body;
use super::markdown::{parse_content_segments, render_markdown, ContentSegment};
use super::side_list::{render_empty, Lit};
use super::text::display_width;
use crate::app::ThreadView;
use crate::app::{DetailView, HoverTarget, InboxRow, MenuTarget};
use crate::components::{truncate_record_info, CellState, CodeBlock, IconView};
use crate::design::{self, IconSize, ICON_COLUMNS, ICON_GAP};
use crate::events::MailView;
use crate::view::{ListRow, ListView, MailRow};
use crate::{App, PaneTab, RecordsTab, Theme};
use aura_ui::icon::Icon;
use ratatui::style::Style;
use ratatui::text::Span;
use ratatui::{layout::Rect, text::Line, Frame};

/// Columns before an unfolded message's text: past the header's chevron
/// and the gap after it, so the text sits under the names.
const BODY_INDENT: usize = ICON_COLUMNS + ICON_GAP;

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
    let rows: Vec<ListRow> = app
        .inbox_rows()
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .map(|(i, row)| {
            let open = matches!(row, InboxRow::Thread { .. }) && shown == Some(row.thread_id());
            ListRow::Mail(mail_row(row, lit.state(i, open)))
        })
        .collect();
    let list = ListView {
        rows,
        first: scroll,
        total: app.inbox_rows().len(),
        ..ListView::default()
    };
    app.set_inbox_rows_area(body.rows(), scroll);
    let tab = PaneTab::Records(RecordsTab::Inbox);
    body.draw_list(frame, app, (tab, list), theme);
}

fn mail_row(row: &InboxRow, state: CellState) -> MailRow {
    match row {
        InboxRow::Thread {
            subject,
            count,
            participants,
            last_ms,
            unread,
            ..
        } => MailRow::Thread {
            state,
            subject: (*subject).to_string(),
            count: *count,
            participants: (*participants).to_string(),
            time: clock(*last_ms),
            unread: *unread,
        },
        InboxRow::Message {
            from_name,
            to_name,
            preview,
            sent_ms,
            reply,
            ..
        } => MailRow::Message {
            state,
            names: format!("{from_name} → {to_name}"),
            preview: (*preview).to_string(),
            time: clock(*sent_ms),
            reply: *reply,
        },
    }
}

/// Every line of the thread view, and the source line of each message's
/// header with the message's id.
///
/// ```text
/// ▸  Lead → scout · 12:01   Please check the tokenizer…
/// ▾  scout → Lead · 12:03 · reply
///    Found two issues:
/// ```
///
/// A folded message is its header and a preview on one line cut to
/// `width`; an unfolded one is its header and its text as markdown,
/// word-wrapped and indented to the names. One blank line parts messages,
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
        let header = (unfolded, selected, app.host_icons());
        lines.push(message_header(mail, header, width, theme));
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

/// `▾  from → to · HH:MM · reply`: the fold chevron in the icon column
/// (the front end's own icon when it draws `icons`), then the names,
/// highlighted when `selected`, and a muted preview after them when
/// folded, all cut to `width`.
fn message_header(
    mail: &MailView,
    (unfolded, selected, icons): (bool, bool, bool),
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let fold = if unfolded {
        Icon::FoldOpen
    } else {
        Icon::FoldClosed
    };
    let reply = if mail.reply { " · reply" } else { "" };
    let header = format!(
        "{} → {} · {}{reply}",
        mail.from_name,
        mail.to_name,
        clock(mail.sent_ms)
    );
    let header = truncate_record_info(&header, width.saturating_sub(BODY_INDENT));
    let fill = if selected {
        Style::default().bg(theme.colors.selection)
    } else {
        Style::default()
    };
    let chevron = IconView::new(fold, IconSize::Small, design::icon_color(theme));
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
    let room = width.saturating_sub(BODY_INDENT + display_width(&header) + 3);
    // The gap stays off the content face, with the chevron, so the names
    // start in their column however the content's runs are set.
    let mut spans = vec![
        chevron.span(icons, fill),
        // As wide as `ICON_GAP`, not a one-column literal, so the names
        // follow the token if it changes.
        Span::styled(format!("{:ICON_GAP$}", ""), fill),
        Span::styled(header, style),
    ];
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
