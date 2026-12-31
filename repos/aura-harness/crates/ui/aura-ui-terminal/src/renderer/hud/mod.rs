//! What the agent on screen has used and is working on: the footer under
//! the input, the notice beside it, and the to-do header and rows the
//! to-do drawer draws. How full its context window is ends the footer's
//! row, past the placement switch (`context_indicator`).
//!
//! ```text
//! YOLO · Opus 5.5 · auto · CM · 96% cached · 2 calls       ● Ready
//! ```
//!
//! `CM` is the two-letter slug of the account serving the model
//! (`indicators`); the alerts (`API offline`, the database's offline
//! line) follow it when there are any.
//!
//! The approval level (`YOLO`) is a button: a click opens the approval
//! dropdown (`app/dropdown.rs`), the three levels with the current one
//! marked. The model (`Opus 5.5`) is one too: a click opens the model
//! picker (`app/model_button.rs`). The rest of the line is text
//! (`buttons`).

mod buttons;
mod indicators;
mod notice;

pub(super) use notice::{drop_covered_lift, notice_band, notice_icon, render_notice};

use super::text::display_width;
use crate::app::format::format_count;
use crate::app::hud::{Hud, SessionStats};
use crate::mode_command::PermissionMode;
use crate::{App, Theme};
use aura_ui_widgets::zui_look::cell_lines;
use buttons::ButtonParts;
use notice::MIN_NOTICE_WIDTH;
use ratatui::{
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    Frame,
};

/// Most rows the to-do drawer lists under its header, two an item.
pub(super) const MAX_TODO_ROWS: usize = 10;

/// Columns kept clear between the stats and the status at the right.
const STATUS_GAP: usize = 2;

const SEPARATOR: &str = " · ";

/// Rows the footer takes under the input box.
pub(super) const FOOTER_ROWS: u16 = 1;

/// What the status line reports usage against: `gate`, or one model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FooterModel {
    Gate,
    Model,
}

impl FooterModel {
    fn of(app: &App) -> Self {
        if app.current_model() == "gate" {
            Self::Gate
        } else {
            Self::Model
        }
    }
}

/// The parts of the status line after the model, most important first.
/// Under `gate` the models used are counted, since each turn may run on a
/// different one.
pub(super) fn status_parts(hud: &Hud, model: FooterModel, theme: &Theme) -> Vec<(String, Color)> {
    let stats = &hud.stats;
    let mut parts = Vec::new();
    push_mode_part(&mut parts, hud.mode, theme);
    push_usage_parts(&mut parts, stats, model, theme);
    push_work_parts(&mut parts, hud, theme);
    parts
}

/// The permission mode, unless it is the default agent mode.
fn push_mode_part(parts: &mut Vec<(String, Color)>, mode: Option<PermissionMode>, theme: &Theme) {
    // Modes are a setting, not a warning: they take the theme's accent.
    match mode {
        None | Some(PermissionMode::Agent) => {}
        Some(PermissionMode::Plan) => {
            parts.push((
                "plan mode (/plan to leave)".to_string(),
                theme.colors.success,
            ));
        }
        Some(mode) => parts.push((format!("{mode} mode"), theme.colors.success)),
    }
}

/// The cache hits, cost, models used and calls made.
fn push_usage_parts(
    parts: &mut Vec<(String, Color)>,
    stats: &SessionStats,
    model: FooterModel,
    theme: &Theme,
) {
    if let Some(hit) = stats.cache_hit_percent() {
        parts.push((format!("{hit}% cached"), theme.colors.muted));
    }
    if let Some(cost) = stats.cost_label() {
        parts.push((cost, theme.colors.muted));
    }
    if model == FooterModel::Gate && !stats.models.is_empty() {
        let models = stats.models.len();
        let plural = if models == 1 { "" } else { "s" };
        parts.push((format!("{models} model{plural}"), theme.colors.muted));
    }
    if stats.calls > 0 {
        let plural = if stats.calls == 1 { "" } else { "s" };
        let calls = format_count(u64::from(stats.calls));
        parts.push((format!("{calls} call{plural}"), theme.colors.muted));
    }
}

/// The background jobs, queued prompts and summaries so far.
fn push_work_parts(parts: &mut Vec<(String, Color)>, hud: &Hud, theme: &Theme) {
    let stats = &hud.stats;
    let jobs = hud.running_jobs();
    if jobs > 0 {
        parts.push((format!("{jobs} in background"), theme.colors.foreground));
    }
    let queued = hud.queued();
    if queued > 0 {
        parts.push((format!("{queued} queued"), theme.colors.foreground));
    }
    if stats.compactions > 0 {
        parts.push((
            format!("summarized {}×", stats.compactions),
            theme.colors.muted,
        ));
    }
}

/// `● Ready`, the spinner while thinking, or what the agent is waiting on.
fn status_spans<'a>(app: &'a App, theme: &Theme) -> Vec<Span<'a>> {
    let status = app.status();
    let (mark, mark_color, text_color) = if status == "Ready" {
        ("●".to_string(), theme.colors.success, theme.colors.muted)
    } else if status.contains("Thinking") {
        (
            app.spinner_char().to_string(),
            theme.colors.muted,
            theme.colors.muted,
        )
    } else {
        // In-progress status (iterations, tool runs): the theme's accent.
        ("◐".to_string(), theme.colors.success, theme.colors.success)
    };
    vec![
        Span::styled(format!("{mark} "), Style::default().fg(mark_color)),
        Span::styled(status, Style::default().fg(text_color)),
    ]
}

/// `parts` joined by separators, dropping the trailing ones that don't fit
/// in `room` columns; with the columns each part was given, its first and
/// its width, or `None` for one left out.
fn fitting<'a>(
    parts: Vec<Vec<Span<'a>>>,
    room: usize,
    theme: &Theme,
) -> (Vec<Span<'a>>, Vec<Option<(usize, usize)>>) {
    let mut used = 0;
    let mut spans = Vec::new();
    let mut placed = vec![None; parts.len()];
    for (index, part) in parts.into_iter().enumerate() {
        let width: usize = part.iter().map(|s| display_width(&s.content)).sum();
        if width == 0 {
            continue;
        }
        // In columns: the separator's dot takes two bytes but one column.
        let sep = if spans.is_empty() {
            0
        } else {
            display_width(SEPARATOR)
        };
        if used + sep + width > room {
            break;
        }
        if sep > 0 {
            spans.push(Span::styled(
                SEPARATOR,
                Style::default().fg(theme.colors.faint),
            ));
        }
        spans.extend(part);
        placed[index] = Some((used + sep, width));
        used += sep + width;
    }
    (spans, placed)
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| display_width(&s.content)).sum()
}

/// Render the footer into `area`: the model, its thinking level, the
/// account's slug, any alert and what the agent has used on the left,
/// with its status at the right. Parts that don't fit drop from the end,
/// so the stats give way before the slug, it before the thinking level,
/// and that before the model. Returns where a
/// notice can go on the row: the gap between the two, or everything left
/// of the status when that gap is too narrow to read.
pub(super) fn render_footer(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) -> Rect {
    if area.height == 0 || area.width == 0 {
        app.set_approval_button_area(None);
        app.set_model_button_area(None);
        return Rect { height: 0, ..area };
    }
    let row = super::host_tab::split_footer(frame, Rect { height: 1, ..area }, app, theme);
    let status = status_spans(app, theme);
    let status_width: usize = status.iter().map(|s| display_width(&s.content)).sum();
    let room = usize::from(row.width).saturating_sub(status_width + STATUS_GAP);

    let (parts, buttons) = footer_parts(app, theme);
    let ring = super::plan_popup::indicator(app, theme, room);
    let reserve = ring
        .as_ref()
        .map_or(0, |r| r.width() + display_width(SEPARATOR));
    let (mut stats, placed) = fitting(parts, room.saturating_sub(reserve), theme);
    let mut ring_area = None;
    if let Some(ring) = ring {
        if !stats.is_empty() {
            stats.push(Span::styled(
                SEPARATOR,
                Style::default().fg(theme.colors.faint),
            ));
        }
        let x = row.x + u16::try_from(spans_width(&stats)).unwrap_or_default();
        let width = u16::try_from(ring.width()).unwrap_or_default();
        ring_area = Some(Rect::new(x, row.y, width, 1));
        stats.push(ring);
    }
    let stats_width = spans_width(&stats);
    cell_lines::paragraph(frame.buffer_mut(), row, Line::from(stats), (0, false));
    let status = Line::from(status).alignment(Alignment::Right);
    cell_lines::paragraph(frame.buffer_mut(), row, status, (0, false));
    buttons::draw_buttons(frame, row, &placed, buttons, app, theme);
    app.set_plan_ring(ring_area);

    let left_of_status = Rect {
        width: u16::try_from(room).unwrap_or(u16::MAX),
        ..row
    };
    let used = u16::try_from(stats_width + STATUS_GAP).unwrap_or(u16::MAX);
    let gap = Rect {
        x: left_of_status.x.saturating_add(used),
        width: left_of_status.width.saturating_sub(used),
        ..left_of_status
    };
    if gap.width >= MIN_NOTICE_WIDTH {
        gap
    } else {
        left_of_status
    }
}

/// The footer's parts, most important first: the permission mode unless
/// it is the agent's, the approval level, the model, its thinking level,
/// the serving account's slug, the alerts and the stats; with where its
/// buttons, the approval level and the model, are among them.
fn footer_parts<'a>(app: &'a App, theme: &Theme) -> (Vec<Vec<Span<'a>>>, ButtonParts) {
    let mut stats = status_parts(app.hud(), FooterModel::of(app), theme).into_iter();
    let mut parts = Vec::new();
    if app.mode() != PermissionMode::Agent {
        if let Some((text, color)) = stats.next() {
            parts.push(vec![Span::styled(text, Style::default().fg(color))]);
        }
    }
    let buttons = ButtonParts {
        approval: parts.len(),
        model: parts.len() + 1,
    };
    parts.push(indicators::approval_indicator_spans(app, theme));
    parts.push(indicators::model_indicator_spans(app, theme));
    parts.push(indicators::thinking_indicator_spans(app, theme));
    parts.push(indicators::account_indicator_spans(app, theme));
    parts.extend(indicators::alert_parts(app, theme));
    parts.extend(stats.map(|(text, color)| vec![Span::styled(text, Style::default().fg(color))]));
    (parts, buttons)
}

/// `text` cut to `width` columns, ending in `…` when cut.
pub(super) fn truncate(text: &str, width: usize) -> String {
    if display_width(text) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 1;
    for c in text.chars() {
        let w = display_width(c.encode_utf8(&mut [0; 4]));
        if used + w > width {
            break;
        }
        used += w;
        out.push(c);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests;
