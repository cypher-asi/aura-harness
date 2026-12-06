//! The notice under the lowest right panel, and the footer line when the
//! right column has no room for it.
//!
//! The panel keeps its height, and its rows stay where they are. Its
//! bottom border is drawn higher, over them, and the notice's own box
//! takes the rows under it, the panel's width and on the panel's
//! background. The words are content text. The glyph stays in the
//! terminal face. A front end that hosts the panels' chrome draws the
//! border by the pixel as it moves: the grid has it on the row it has
//! passed, and the rest of the way is a [`NoticeLift`].

use super::super::chrome::border_color;
use super::super::columns::split_right_column;
use super::super::text::display_width;
use crate::app::{NoticeLift, NotificationType};
use crate::components::{notice_fits, notice_layout, render_notice_box, NoticeBox};
use crate::BorderPanel;
use crate::{App, Theme};
use aura_ui_widgets::zui_look::{cell_lines, frame as zui_frame};
use ratatui::{
    buffer::{Buffer, Cell},
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span},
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
    /// Which panel it is, whose border choice the notice's lines follow
    kind: BorderPanel,
    rows: u16,
    /// How much of a row above `rows` the border is, for a front end that
    /// draws it by the pixel
    up: f32,
}

impl NoticeBand {
    /// Whether the border is up at all.
    fn open(self) -> bool {
        self.rows > 0 || self.up > 0.0
    }

    /// The border partway between two rows, as the front end draws it.
    fn lift(self) -> Option<NoticeLift> {
        (self.up > 0.0).then(|| NoticeLift {
            x: self.panel.x,
            width: self.panel.width,
            row: self.border().y,
            bottom: self.panel.bottom().saturating_sub(1),
            up: self.up,
        })
    }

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
/// `None` leaves the notice to the footer. The grid has the border on the
/// row nearest where it is, or, for a front end that draws the rest of
/// the way, the last row it has passed.
pub(in crate::renderer) fn notice_band(right: Option<Rect>, app: &mut App) -> Option<NoticeBand> {
    let (records, sandbox) = split_right_column(right, app);
    let lowest = sandbox
        .map(|panel| (panel, BorderPanel::Side))
        .or(records.map(|panel| (panel, BorderPanel::Kernel)))
        .filter(|&(panel, _)| notice_fits(LEAD, panel.width, max_rows(panel)));
    let panel = lowest.map(|(panel, _)| panel);
    let need = panel
        .zip(app.notifications.visible())
        .map_or(0, |(panel, (text, _))| {
            notice_layout(text, LEAD, panel.width, max_rows(panel)).rows
        });
    let now = app.frame_now();
    let lift = app.notifications.band(need, now);
    let by_pixel = app.host_chrome();
    lowest.map(|(panel, kind)| {
        let lift = lift.clamp(0.0, f32::from(max_rows(panel)));
        let whole = if by_pixel { lift.floor() } else { lift.round() };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rows = whole as u16;
        NoticeBand {
            panel,
            kind,
            rows,
            up: if by_pixel { lift - whole } else { 0.0 },
        }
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
    let open = band.filter(|band| band.open());
    app.set_notice_area(open.map(NoticeBand::area));
    if band.is_some() {
        let read = open.and_then(|band| render_band(frame, band, app, theme));
        let lift = open.and_then(NoticeBand::lift);
        let notices = &mut app.notifications;
        notices.lifted = lift;
        notices.under_lift.clear();
        if let Some(lift) = lift {
            let cells = lift_cells(frame.buffer_mut(), lift).flatten().cloned();
            notices.under_lift.extend(cells);
        }
        return read;
    }
    let (msg, kind) = app.notification()?;
    if footer.height == 0 || footer.width == 0 {
        return None;
    }
    let age = app.notification_age();
    Some(render_footer_line(frame, footer, (msg, *kind), age, theme))
}

/// Leave the border on its row when a menu, card or modal was drawn after
/// the band over any cell the front end draws the rest of the way over:
/// it draws over everything else in the frame.
pub(in crate::renderer) fn drop_covered_lift(buffer: &Buffer, app: &mut App) {
    let notices = &mut app.notifications;
    let kept = notices
        .lifted
        .is_some_and(|lift| lift_cells(buffer, lift).eq(notices.under_lift.iter().map(Some)));
    if !kept {
        notices.lifted = None;
    }
}

/// The cells the front end draws `lift` over: the panel's, from the row
/// the border rises into down to the panel's own bottom row.
fn lift_cells(buffer: &Buffer, lift: NoticeLift) -> impl Iterator<Item = Option<&Cell>> {
    let columns = lift.x..lift.x.saturating_add(lift.width);
    (lift.row.saturating_sub(1)..=lift.bottom)
        .flat_map(move |y| columns.clone().map(move |x| buffer.cell((x, y))))
}

/// The panel's bottom border raised over its rows, the rows under it
/// left to the panel's background, and the notice's box in them once the
/// border is up, faded as far as it has come in. With the panel's border
/// off (`Theme::borders`) neither the raised border nor the box's draws a
/// line, and the words keep their cells.
fn render_band(frame: &mut Frame, band: NoticeBand, app: &App, theme: &Theme) -> Option<Duration> {
    let border = band.border();
    let outlined = theme.borders.of(band.kind);
    zui_frame::clear(frame.buffer_mut(), band.area());
    if outlined {
        let rule = "─".repeat(usize::from(border.width.saturating_sub(2)));
        cell_lines::write(
            frame.buffer_mut(),
            (border.x, border.y),
            &format!("└{rule}┘"),
            border.width,
            Style::default().fg(border_color(theme)),
        );
    }
    let notices = &app.notifications;
    let (text, kind) = notices.visible().filter(|_| notices.box_shown())?;
    let (icon, icon_color) = notice_icon(*kind, theme);
    let layout = notice_layout(text, LEAD, band.panel.width, band.rows);
    #[allow(clippy::cast_precision_loss)]
    let row_read = layout.text_width.max(1) as f32 / NOTICE_SPEED;
    let scrolled = app.notification_age().saturating_sub(NOTICE_LEAD);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let scroll = ((scrolled.as_secs_f32() / row_read) as usize).min(layout.overflow);
    let area = band.notice();
    render_notice_box(
        frame,
        area,
        NoticeBox {
            icon,
            icon_color,
            text,
            border: border_color(theme),
            outlined,
            scroll,
        },
        theme,
    );
    crate::animation::fade_area(
        frame.buffer_mut(),
        area,
        notices.fade(app.frame_now()),
        theme,
    );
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
    zui_frame::clear(frame.buffer_mut(), row);
    let line = line.alignment(Alignment::Right);
    cell_lines::paragraph(frame.buffer_mut(), row, line, (0, false));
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
