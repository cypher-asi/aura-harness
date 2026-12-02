//! The notice beside the footer, and the band it opens under the lowest
//! right panel.
//!
//! A notice that fits one line sits on the footer. A longer one lifts the
//! panel's bottom border and fades into the rows that open, at the
//! panel's full width and on the panel's own background. The words are
//! content text. The glyph stays in the terminal face.

use super::super::columns::split_right_column;
use super::super::text::display_width;
use crate::app::NotificationType;
use crate::components::{notice_layout, render_band, Band, BandLayout};
use crate::{App, Theme};
use ratatui::{
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph},
    Frame,
};
use std::time::Duration;

/// Narrowest gap in the footer a notice goes in beside the stats.
pub(super) const MIN_NOTICE_WIDTH: u16 = 24;

/// How long a notice too long for its row waits before it scrolls.
const NOTICE_LEAD: Duration = Duration::from_millis(1500);

/// How fast a notice too long for its rows scrolls, in columns a second.
const NOTICE_SPEED: f32 = 16.0;

/// Rows the lowest panel keeps when a band opens under it: its header,
/// a line of content, and its borders.
const MIN_PANEL: u16 = 4;

/// The lowest right panel, shortened by the open band, and the band
/// itself. The band is the panel's width.
pub(in crate::renderer) fn carve_right(
    right: Option<Rect>,
    app: &App,
) -> (Option<Rect>, Option<Rect>, Option<Rect>) {
    let (records, sandbox) = split_right_column(right, app);
    let Some(panel) = sandbox.or(records) else {
        return (records, sandbox, None);
    };
    let rows = open_rows(app, panel).min(panel.height.saturating_sub(MIN_PANEL));
    if rows == 0 {
        return (records, sandbox, None);
    }
    let body = Rect {
        height: panel.height - rows,
        ..panel
    };
    let slot = Rect {
        y: body.bottom(),
        height: rows,
        ..panel
    };
    if sandbox.is_some() {
        (records, Some(body), Some(slot))
    } else {
        (Some(body), None, Some(slot))
    }
}

/// Columns of the status glyph and the space after it. Every glyph the
/// notice uses is one column.
const LEAD: usize = 2;

/// Rows the border has opened for the notices in this burst.
fn open_rows(app: &App, panel: Rect) -> u16 {
    let target = app
        .notifications
        .burst()
        .iter()
        .map(|(text, _)| notice_layout(text, LEAD, panel.width, panel.height).rows)
        .max()
        .unwrap_or(0);
    app.notifications.open_rows(target)
}

/// Render the notification. Text that fits sits at the right of `area`.
/// Longer text fades into `slot`, the rows the lowest right panel gave
/// up, when there is one; otherwise it waits, then scrolls left until
/// its end shows. Returns how long the text takes to scroll to its end,
/// zero when it fits.
pub(in crate::renderer) fn render_notice(
    frame: &mut Frame,
    (area, slot): (Rect, Option<Rect>),
    app: &mut App,
    theme: &Theme,
) -> Option<Duration> {
    if let Some(slot) = slot.filter(|slot| slot.height > 0 && slot.width > 0) {
        if app.notifications.words_shown() {
            return render_slot(frame, slot, app, theme);
        }
        frame.render_widget(Clear, slot);
        return None;
    }
    let (msg, kind) = app.notification()?;
    if area.height == 0 || area.width == 0 {
        return None;
    }
    render_footer_line(frame, area, (msg, *kind), app.notification_age(), theme)
}

/// The open band: the panel's width, the panel's background, the words
/// in the content face. `slot.height` is the rows the panel gave up, so
/// measuring against three times that caps the wrap at the slot.
fn render_slot(frame: &mut Frame, slot: Rect, app: &mut App, theme: &Theme) -> Option<Duration> {
    let fade = app.notifications.fade();
    let age = app.notification_age();
    let (msg, kind) = app.notifications.visible()?.clone();
    let (icon, color) = notice_icon(kind, theme);
    let lead = display_width(icon) + 1;
    let BandLayout {
        overflow,
        text_width,
        ..
    } = notice_layout(&msg, lead, slot.width, slot.height.saturating_mul(3).max(3));
    #[allow(clippy::cast_precision_loss)]
    let row_read = text_width.max(1) as f32 / NOTICE_SPEED;
    let scrolled = age.saturating_sub(NOTICE_LEAD);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let scroll = ((scrolled.as_secs_f32() / row_read) as usize).min(overflow);
    render_band(
        frame,
        slot,
        Band {
            icon,
            icon_color: color,
            text: &msg,
            fade,
            scroll,
        },
        theme,
    );
    #[allow(clippy::cast_precision_loss)]
    let read = NOTICE_LEAD + Duration::from_secs_f32(overflow as f32 * row_read);
    Some(if overflow == 0 { Duration::ZERO } else { read })
}

/// One line at the right of `area`. Words are content text. A line that
/// does not fit waits, then scrolls.
fn render_footer_line(
    frame: &mut Frame,
    area: Rect,
    (msg, kind): (&str, NotificationType),
    age: Duration,
    theme: &Theme,
) -> Option<Duration> {
    let row = Rect {
        y: area.bottom() - 1,
        height: 1,
        ..area
    };
    let (icon, color) = notice_icon(kind, theme);
    let lead = format!("{icon} ");
    let room = usize::from(row.width).saturating_sub(display_width(&lead));
    let text = msg.split_whitespace().collect::<Vec<_>>().join(" ");
    let overflow = display_width(&text).saturating_sub(room);
    #[allow(clippy::cast_precision_loss)]
    let read = NOTICE_LEAD + Duration::from_secs_f32(overflow as f32 / NOTICE_SPEED);
    let scrolled = age.saturating_sub(NOTICE_LEAD);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let offset = ((scrolled.as_secs_f32() * NOTICE_SPEED) as usize).min(overflow);
    let line = Line::from(vec![
        Span::styled(lead, Style::default().fg(color)),
        Span::styled(
            columns(&text, offset, room),
            crate::components::content_text(theme),
        ),
    ]);
    frame.render_widget(Clear, row);
    frame.render_widget(Paragraph::new(line).alignment(Alignment::Right), row);
    Some(if overflow == 0 { Duration::ZERO } else { read })
}

/// The glyph that leads a notification of `kind`, and its color.
pub(in crate::renderer) const fn notice_icon(
    kind: NotificationType,
    theme: &Theme,
) -> (&'static str, ratatui::style::Color) {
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
