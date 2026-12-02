//! The notice under the lowest right panel, and the footer line when the
//! right column has no room for it.
//!
//! The panel keeps its height, and its rows stay where they are. Its
//! bottom border is drawn higher, over them, and the notice's own box
//! takes the rows under it, the panel's width and on the panel's
//! background. The words are content text. The glyph stays in the
//! terminal face.

use super::super::chrome::border_color;
use super::super::columns::split_right_column;
use super::super::text::display_width;
use crate::app::NotificationType;
use crate::components::{notice_fits, notice_layout, render_notice_box, NoticeBox};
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

/// Rows the lowest panel keeps in view above its raised border: its
/// header bar, its top border and a row.
const MIN_PANEL: u16 = 3;

/// Columns of the status glyph and the space after it. Every glyph the
/// notice uses is one column.
const LEAD: usize = 2;

/// Where the notice goes this frame: the lowest right panel, and the rows
/// at its bottom the notice's box takes, none while it is closed.
#[derive(Debug, Clone, Copy)]
pub(in crate::renderer) struct NoticeBand {
    panel: Rect,
    rows: u16,
}

impl NoticeBand {
    /// What is drawn over the panel: its raised bottom border and the
    /// box under it.
    const fn area(self) -> Rect {
        Rect {
            y: self.panel.bottom().saturating_sub(self.rows + 1),
            height: self.rows + 1,
            ..self.panel
        }
    }

    /// The panel's bottom border, `rows` above its own.
    const fn border(self) -> Rect {
        Rect {
            height: 1,
            ..self.area()
        }
    }

    /// The notice's box, down to the panel's own bottom row.
    const fn notice(self) -> Rect {
        Rect {
            y: self.panel.bottom().saturating_sub(self.rows),
            height: self.rows,
            ..self.panel
        }
    }
}

/// The most rows the notice's box takes in `panel`: a third of it, and
/// never so many that the panel shows less than [`MIN_PANEL`] rows above
/// its raised border.
fn max_rows(panel: Rect) -> u16 {
    (panel.height / 3)
        .max(3)
        .min(panel.height.saturating_sub(MIN_PANEL + 1))
}

/// Move the notice's border for this frame, and say where the notice
/// goes: the lowest right panel, when it has room for the notice's box.
/// `None` leaves the notice to the footer.
pub(in crate::renderer) fn notice_band(right: Option<Rect>, app: &mut App) -> Option<NoticeBand> {
    let (records, sandbox) = split_right_column(right, app);
    let panel = sandbox
        .or(records)
        .filter(|&panel| notice_fits(LEAD, panel.width, max_rows(panel)));
    let need = panel
        .zip(app.notifications.visible())
        .map_or(0, |(panel, (text, _))| {
            notice_layout(text, LEAD, panel.width, max_rows(panel)).rows
        });
    let rows = app.notifications.band(need);
    panel.map(|panel| NoticeBand {
        panel,
        rows: rows.min(max_rows(panel)),
    })
}

/// Render the notification: in its box under the lowest right panel when
/// there is a `band` for it, else at the right of `footer`, where a line
/// too long for it waits, then scrolls left until its end shows. Returns
/// how long the words take to scroll to their end, zero when they fit.
pub(in crate::renderer) fn render_notice(
    frame: &mut Frame,
    (footer, band): (Rect, Option<NoticeBand>),
    app: &mut App,
    theme: &Theme,
) -> Option<Duration> {
    let open = band.filter(|band| band.rows > 0);
    app.set_notice_area(open.map(NoticeBand::area));
    if band.is_some() {
        return open.and_then(|band| render_band(frame, band, app, theme));
    }
    let (msg, kind) = app.notification()?;
    if footer.height == 0 || footer.width == 0 {
        return None;
    }
    let age = app.notification_age();
    Some(render_footer_line(frame, footer, (msg, *kind), age, theme))
}

/// The panel's bottom border raised over its rows, and the notice's box
/// under it with the words while they are shown.
fn render_band(frame: &mut Frame, band: NoticeBand, app: &App, theme: &Theme) -> Option<Duration> {
    let border = band.border();
    let rule = "─".repeat(usize::from(border.width.saturating_sub(2)));
    frame.render_widget(Clear, border);
    frame.buffer_mut().set_stringn(
        border.x,
        border.y,
        format!("└{rule}┘"),
        usize::from(border.width),
        Style::default().fg(border_color(theme)),
    );
    let notices = &app.notifications;
    let words = notices.words_shown();
    let (text, kind) = notices
        .visible()
        .map_or(("", None), |(text, kind)| (text.as_str(), Some(*kind)));
    let (icon, icon_color) = kind.map_or(("", theme.colors.foreground), |kind| {
        notice_icon(kind, theme)
    });
    let layout = notice_layout(text, LEAD, band.panel.width, band.rows);
    #[allow(clippy::cast_precision_loss)]
    let row_read = layout.text_width.max(1) as f32 / NOTICE_SPEED;
    let scrolled = app.notification_age().saturating_sub(NOTICE_LEAD);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let scroll = ((scrolled.as_secs_f32() / row_read) as usize).min(layout.overflow);
    render_notice_box(
        frame,
        band.notice(),
        NoticeBox {
            icon,
            icon_color,
            text,
            border: border_color(theme),
            fade: words.then(|| notices.fade()),
            scroll,
        },
        theme,
    );
    if !words {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let read = NOTICE_LEAD + Duration::from_secs_f32(layout.overflow as f32 * row_read);
    Some(if layout.overflow == 0 {
        Duration::ZERO
    } else {
        read
    })
}

/// One line at the right of `area`. Words are content text. A line that
/// does not fit waits, then scrolls.
fn render_footer_line(
    frame: &mut Frame,
    area: Rect,
    (msg, kind): (&str, NotificationType),
    age: Duration,
    theme: &Theme,
) -> Duration {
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
    if overflow == 0 {
        Duration::ZERO
    } else {
        read
    }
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
