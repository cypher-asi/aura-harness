//! The notice beside the footer, and its longer form raised over a panel.

use super::super::text::{display_width, wrap_words};
use crate::app::NotificationType;
use crate::components::popup_block;
use crate::{App, Theme};
use ratatui::{
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Clear, Padding, Paragraph},
    Frame,
};
use std::time::Duration;

/// Narrowest gap in the footer a notice goes in beside the stats.
pub(super) const MIN_NOTICE_WIDTH: u16 = 24;

/// How long a notice too long for its row waits before it scrolls.
const NOTICE_LEAD: Duration = Duration::from_millis(1500);

/// How fast a notice too long for its row scrolls, in columns a second.
const NOTICE_SPEED: f32 = 16.0;

/// Render the notification on one row of `area`, the bottom-right of the
/// screen that no panel covers. Text that fits sits at the right. Longer
/// text wraps in a box over the bottom third of `panel`, the lowest panel
/// of the right column, when there is one; otherwise it waits, then
/// scrolls left until its end shows. Returns how long the text takes to
/// scroll to its end, zero when it fits.
pub(in crate::renderer) fn render_notice(
    frame: &mut Frame,
    (area, panel): (Rect, Option<Rect>),
    app: &App,
    theme: &Theme,
) -> Option<Duration> {
    let (msg, kind) = app.notification()?;
    if area.height == 0 || area.width == 0 {
        return None;
    }
    let row = Rect {
        y: area.bottom() - 1,
        height: 1,
        ..area
    };
    let (icon, color) = notice_icon(*kind, theme);
    let lead = format!("{icon} ");
    let room = usize::from(row.width).saturating_sub(display_width(&lead));
    let text = msg.split_whitespace().collect::<Vec<_>>().join(" ");
    let overflow = display_width(&text).saturating_sub(room);
    if overflow > 0 {
        let lead = Span::styled(lead.clone(), Style::default().fg(color));
        let raised = panel.and_then(|panel| {
            render_raised_notice(frame, panel, (lead, &text), app.notification_age(), theme)
        });
        if raised.is_some() {
            return raised;
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let read = NOTICE_LEAD + Duration::from_secs_f32(overflow as f32 / NOTICE_SPEED);

    let scrolled = app.notification_age().saturating_sub(NOTICE_LEAD);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let offset = ((scrolled.as_secs_f32() * NOTICE_SPEED) as usize).min(overflow);
    let line = Line::from(vec![
        Span::styled(lead, Style::default().fg(color)),
        Span::styled(
            columns(&text, offset, room),
            Style::default().fg(theme.colors.foreground),
        ),
    ]);
    frame.render_widget(Clear, row);
    frame.render_widget(Paragraph::new(line).alignment(Alignment::Right), row);
    Some(if overflow == 0 { Duration::ZERO } else { read })
}

/// Narrowest a notice is wrapped to over a panel.
const MIN_RAISED_WIDTH: usize = 16;

/// Columns a raised notice's text keeps from each side of its panel: the
/// panel's border, a blank column, the box's border and its padding.
const RAISED_INSET: usize = 4;

/// Render `text` wrapped in a box over the bottom third of `panel`, a
/// menu's border on a `surface` fill, a blank column in from the panel's
/// sides and standing on its bottom border, with `lead` before the top
/// row shown. Text with more rows than the box holds waits, then scrolls
/// up a row at a time, as fast as a row reads at [`NOTICE_SPEED`].
/// Returns how long it takes to scroll to its end, or `None` when the
/// third has no room.
fn render_raised_notice(
    frame: &mut Frame,
    panel: Rect,
    (lead, text): (Span<'_>, &str),
    age: Duration,
    theme: &Theme,
) -> Option<Duration> {
    let lead_width = display_width(&lead.content);
    // The box's top and bottom borders take two rows of the third.
    let rows = usize::from(panel.height / 3).saturating_sub(2);
    let width = usize::from(panel.width).saturating_sub(2 * RAISED_INSET + lead_width);
    if rows == 0 || width < MIN_RAISED_WIDTH {
        return None;
    }
    let lines = wrap_words(text, width);
    let shown = lines.len().min(rows);
    let overflow = lines.len() - shown;
    #[allow(clippy::cast_precision_loss)]
    let row_read = width as f32 / NOTICE_SPEED;
    let scrolled = age.saturating_sub(NOTICE_LEAD).as_secs_f32();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let first = ((scrolled / row_read) as usize).min(overflow);

    let height = u16::try_from(shown + 2).unwrap_or(u16::MAX);
    let inside = Rect {
        x: panel.x + 1,
        y: panel.bottom() - 1 - height,
        width: panel.width - 2,
        height,
    };
    let card = Rect {
        x: inside.x + 1,
        width: inside.width - 2,
        ..inside
    };
    // The desktop paints the box over a list drawn taller than the grid's
    // rows; only a fill hides that list's text under it.
    let block = popup_block(None, None, theme)
        .style(Style::default().bg(theme.colors.surface))
        .padding(Padding::horizontal(1));
    let body_lines = raised_lines(lines, &lead, (first, shown), theme);
    frame.render_widget(Clear, inside);
    frame.render_widget(Paragraph::new(body_lines).block(block), card);
    #[allow(clippy::cast_precision_loss)]
    let read = NOTICE_LEAD + Duration::from_secs_f32(overflow as f32 * row_read);
    Some(if overflow == 0 { Duration::ZERO } else { read })
}

/// The `shown` rows of `lines` from `first`, `lead` before the top one
/// and later ones indented under its text.
fn raised_lines<'a>(
    lines: Vec<String>,
    lead: &Span<'a>,
    (first, shown): (usize, usize),
    theme: &Theme,
) -> Vec<Line<'a>> {
    let indent = " ".repeat(display_width(&lead.content));
    let text_style = Style::default().fg(theme.colors.foreground);
    lines
        .into_iter()
        .skip(first)
        .take(shown)
        .enumerate()
        .map(|(i, line)| {
            let lead = if i == 0 {
                lead.clone()
            } else {
                Span::raw(indent.clone())
            };
            Line::from(vec![lead, Span::styled(line, text_style)])
        })
        .collect()
}

/// The glyph that leads a notification of `kind`, and its color.
pub(in crate::renderer) const fn notice_icon(
    kind: NotificationType,
    theme: &Theme,
) -> (&'static str, Color) {
    match kind {
        NotificationType::Success => ("✓", theme.colors.success),
        NotificationType::Warning => ("!", theme.colors.warning),
        NotificationType::Error => ("✗", theme.colors.error),
    }
}

/// The `width` columns of `text` after its first `skip`, with a space for
/// half of a wide character cut at either end.
pub(super) fn columns(text: &str, skip: usize, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut out = String::new();
    let (mut at, mut used) = (0, 0);
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        let start = at;
        at += w;
        if at <= skip {
            continue;
        }
        if start < skip {
            out.push(' ');
            used += 1;
            continue;
        }
        if used + w > width {
            if used < width {
                out.push(' ');
            }
            break;
        }
        out.push(c);
        used += w;
    }
    out
}
