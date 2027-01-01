//! Subscription indicator after the chat's call count and its scrollable card.
use super::context_popup::{card_columns, card_rows};
use super::hover_card::{self, FRAME_COLUMNS, FRAME_ROWS};
use crate::app::{
    subscription::{bar, duration, label, now, REFRESH},
    HoverTarget,
};
use crate::{ring_symbol, App, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    Frame,
};

fn color(percent: u32, theme: &Theme) -> Color {
    match percent {
        95.. => theme.colors.error,
        75.. => theme.colors.warning,
        _ => theme.colors.success,
    }
}

pub(super) fn indicator(app: &App, theme: &Theme, room: usize) -> Option<Span<'static>> {
    if room < 23
        || !app.shell_app().is_home()
        || app.page_in_chat_column()
        || app.usage_plans().next().is_none()
    {
        return None;
    }
    let percent = app.plan_percent();
    let ring = ring_symbol(u64::from(percent.unwrap_or(0)), app.host_rings());
    let text = percent.map_or_else(|| "—".into(), |p| format!("{p}%"));
    let mut style = Style::default().fg(percent.map_or(theme.colors.muted, |p| color(p, theme)));
    if app.hover() == Some(HoverTarget::PlanRing) && app.modal().is_none() {
        style = style.bg(theme.colors.surface_hover);
    }
    Some(Span::styled(format!("{ring} {text}"), style))
}

pub(super) fn render(
    frame: &mut Frame,
    chat: Rect,
    app: &mut App,
    theme: &Theme,
) -> Option<(Rect, usize)> {
    if app.hover() != Some(HoverTarget::PlanRing) || app.modal().is_some() {
        return None;
    }
    let ring = app.plan_ring_area()?;
    let (x, width) = card_columns(chat, ring, 58)?;
    let mut buttons = Vec::new();
    let lines = lines(app, usize::from(width) - FRAME_COLUMNS, theme, &mut buttons);
    let (y, height) = card_rows(chat, ring, lines.len())?;
    let area = Rect::new(x, y, width, height);
    let rows = usize::from(height) - FRAME_ROWS;
    let max = lines.len().saturating_sub(rows);
    let scroll = app.context_card_scroll().min(max);
    app.set_refresh_rows(
        buttons
            .into_iter()
            .filter_map(|(index, id)| {
                let offset = index.checked_sub(scroll)?;
                let row = y + 1 + u16::try_from(offset).ok()?;
                let cols = u16::try_from(REFRESH.len())
                    .ok()?
                    .min(width.saturating_sub(4));
                (offset < rows).then_some((Rect::new(x + 2, row, cols, 1), id))
            })
            .collect(),
    );
    hover_card::draw_scrolled(frame, area, lines, scroll, app, theme);
    Some((area, max))
}

fn lines(
    app: &App,
    width: usize,
    theme: &Theme,
    buttons: &mut Vec<(usize, String)>,
) -> Vec<Line<'static>> {
    let now = now();
    let muted = Style::default().fg(theme.colors.muted);
    let accent = Style::default().fg(theme.colors.success);
    let title = Style::default().fg(theme.colors.text);
    let mut lines = vec![Line::styled("PLAN USAGE", title)];
    // Keep the account behind the ring first, then preserve link order.
    let mut plans: Vec<_> = app.usage_plans().collect();
    plans.sort_by_key(|(_, plan)| !app.plan_reading(&plan.id).is_some_and(|u| u.selected));
    for (_, plan) in plans {
        let usage = app.plan_reading(&plan.id);
        let mut heading = vec![Span::styled(plan.name(), title)];
        if usage.is_some_and(|u| u.selected) {
            heading.push(Span::styled("  ·  Current", accent));
        }
        lines.push(Line::default());
        lines.push(Line::from(heading));
        if let Some(email) = &plan.email {
            lines.push(Line::styled(email.clone(), muted));
        }
        let before = lines.len();
        for w in usage.into_iter().flat_map(|u| &u.windows) {
            if w.resets_at.is_some_and(|end| end <= now) {
                continue;
            }
            let name = format!("{:<15} {:>3}%", label(&w.window), w.percent);
            let reset = w.resets_at.map_or_else(
                || "Reset unknown".into(),
                |end| format!("Resets in {}", duration(end - now)),
            );
            let style = Style::default().fg(color(w.percent, theme));
            if width < 52 {
                lines.push(Line::styled(name, style));
                lines.push(Line::styled(reset, muted));
            } else {
                lines.push(Line::from(vec![
                    Span::styled(name, title),
                    Span::styled(format!("  {}  ", bar(w.percent, 11)), style),
                    Span::styled(reset, muted),
                ]));
            }
        }
        if before == lines.len() {
            lines.push(Line::styled("No current reading", muted));
        }
        buttons.push((lines.len(), plan.id.clone()));
        lines.push(Line::from(vec![
            Span::styled(REFRESH, accent),
            Span::styled(format!("  {}", app.refresh_label(&plan.id, now)), muted),
        ]));
    }
    lines
}
