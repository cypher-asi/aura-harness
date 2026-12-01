//! One row of INBOX: a thread, or a message of an unfolded thread.

use super::Theme;
use crate::components::{cell_style, truncate_record_info, CellState};
use crate::renderer::display_width;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// Columns before a thread's subject: ` ● ▾ `.
const THREAD_PREFIX: usize = 5;

/// Columns before a message's names.
const MESSAGE_INDENT: &str = "     ";

/// The fewest subject columns a thread row keeps before it drops its
/// participants.
const MIN_SUBJECT: usize = 8;

/// The fewest preview columns a message row draws; fewer drop it.
const MIN_PREVIEW: usize = 4;

/// A thread, or one message of an unfolded thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailRow {
    /// ` ● ▾ subject (3)      Lead ↔ scout  12:04 `
    Thread {
        state: CellState,
        subject: String,
        count: usize,
        participants: String,
        time: String,
        unread: bool,
        expanded: bool,
    },
    /// `     ↩ scout → Lead   Found two issues: …   12:03 `
    Message {
        state: CellState,
        names: String,
        preview: String,
        time: String,
        reply: bool,
    },
}

impl MailRow {
    /// The row `width` columns wide.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        match self {
            Self::Thread {
                state,
                subject,
                count,
                participants,
                time,
                unread,
                expanded,
            } => thread_line(
                width,
                theme,
                *state,
                &Thread {
                    subject,
                    count: *count,
                    participants,
                    time,
                    unread: *unread,
                    expanded: *expanded,
                },
            ),
            Self::Message {
                state,
                names,
                preview,
                time,
                reply,
            } => message_line(
                width,
                theme,
                *state,
                &Message {
                    names,
                    preview,
                    time,
                    reply: *reply,
                },
            ),
        }
    }
}

struct Thread<'a> {
    subject: &'a str,
    count: usize,
    participants: &'a str,
    time: &'a str,
    unread: bool,
    expanded: bool,
}

struct Message<'a> {
    names: &'a str,
    preview: &'a str,
    time: &'a str,
    reply: bool,
}

/// The styles of one row's pieces, on the row's fill.
struct RowStyles {
    fill: Style,
    text: Style,
    muted: Style,
    accent: Style,
}

impl RowStyles {
    fn of(theme: &Theme, state: CellState) -> Self {
        let cell = cell_style(theme, state, crate::components::content_text(theme));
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

fn thread_line(width: usize, theme: &Theme, state: CellState, row: &Thread<'_>) -> Line<'static> {
    let styles = RowStyles::of(theme, state);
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

fn message_line(width: usize, theme: &Theme, state: CellState, row: &Message<'_>) -> Line<'static> {
    let styles = RowStyles::of(theme, state);
    let marker = if row.reply { "↩ " } else { "  " };
    let indent = display_width(MESSAGE_INDENT) + display_width(marker);
    let end = format!("  {} ", row.time);
    let names_room = width.saturating_sub(indent + display_width(&end)).max(1);
    let names = truncate_record_info(row.names, names_room);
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
