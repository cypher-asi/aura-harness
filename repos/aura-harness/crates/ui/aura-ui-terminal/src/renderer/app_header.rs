//! The app's own header bar across the top: the title at the left, the
//! sign-in status and the hamburger button that shows or hides the right
//! column at the right, and the model and thinking indicators the HUD
//! shares.

use super::*;
use crate::app::approval_label;
use crate::app::format::short_model_label;
use crate::components::{Button, ButtonContent};
use crate::design::ButtonSize;

/// The hamburger button that shows or hides the right column, lit while
/// `hovered`: a small button, its padding the blank before the status
/// and the blank after its glyph against the header's end. A front end
/// that draws the chrome leaves the cells blank and draws its own.
fn side_toggle(hovered: bool) -> Button {
    Button::new(ButtonContent::Icon(crate::Icon::Menu), ButtonSize::Small).with_hover(hovered)
}

/// Render the header bar: the title on the left, the sign-in status and
/// the hamburger button that shows or hides the right column on the right.
pub(super) fn render_header(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let button = side_toggle(app.hover() == Some(crate::app::HoverTarget::SideToggle));
    let width = u16::try_from(button.width()).unwrap_or(u16::MAX);
    let toggle = (area.width >= 40 && area.height > 0)
        .then(|| Rect::new(area.right() - width, area.y, width, 1));
    app.set_side_toggle_area(toggle);
    if let Some(cell) = toggle {
        if !app.host_chrome() {
            let span = button.span(theme, app.host_icons(), Style::default());
            frame.render_widget(Paragraph::new(span), cell);
        }
    }
    // The button's padding is the column of space the status keeps from
    // its glyph.
    let area = Rect {
        width: area
            .width
            .saturating_sub(toggle.map_or(0, |cell| cell.width)),
        ..area
    };

    let status_spans = header_status_spans(app, theme);
    let status_width = spans_width(&status_spans);
    let right_width = u16::try_from(status_width.max(30) + 1).unwrap_or(u16::MAX);

    let header_layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(right_width)])
        .split(area);

    let title = Line::from(vec![
        Span::styled("AURA", Style::default().fg(theme.colors.foreground)),
        Span::styled(" CLI", Style::default().fg(theme.colors.muted)),
    ]);
    frame.render_widget(Paragraph::new(title), header_layout[0]);

    let right = Line::from(status_spans);
    frame.render_widget(
        Paragraph::new(right).alignment(Alignment::Right),
        header_layout[1],
    );
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| text::display_width(&s.content)).sum()
}

/// `● local` when signed out, otherwise the one sign-in that serves the
/// chat's model: `● CLAUDE MAX 20X`. While the Postgres sync's database
/// is offline its line comes first: `Database offline, 3 changes waiting
/// to sync · ● CLAUDE MAX 20X`.
/// It follows the model as it changes; when no sign-in serves it (a local
/// model, say) the first one is shown. The dot reflects API connectivity.
/// A front end that draws the chrome shows it in its own top bar, as the
/// header row is not drawn then.
pub fn header_status_spans<'a>(app: &'a App, theme: &Theme) -> Vec<Span<'a>> {
    let (icon, icon_color) = if app.api_active() {
        ("● ", theme.colors.success)
    } else {
        ("○ ", theme.colors.error)
    };
    let muted = Style::default().fg(theme.colors.muted);
    let signed_in = Style::default().fg(theme.colors.primary);

    // Each sign-in, tagged with the provider id it serves models for.
    let mut segments: Vec<(Option<&str>, Vec<Span<'a>>)> = Vec::new();
    if let Some(user) = app.user() {
        segments.push((
            Some("zos"),
            vec![Span::styled(user, signed_in), Span::styled(" (zOS)", muted)],
        ));
    }
    for plan in app.plans() {
        segments.push((
            plan.split_whitespace().next(),
            vec![Span::styled(plan.to_uppercase(), signed_in)],
        ));
    }
    if segments.is_empty() {
        segments.push((None, vec![Span::styled("local", muted)]));
    }

    let active = current_provider(app)
        .and_then(|provider| {
            segments
                .iter()
                .position(|(id, _)| id.is_some_and(|id| id.eq_ignore_ascii_case(provider)))
        })
        .unwrap_or(0);

    let mut spans = Vec::new();
    if let Some(line) = app.db_sync() {
        spans.push(Span::styled(
            line,
            Style::default().fg(theme.colors.warning),
        ));
        spans.push(Span::styled(" · ", Style::default().fg(theme.colors.faint)));
    }
    spans.push(Span::styled(icon, Style::default().fg(icon_color)));
    if let Some((_, segment)) = segments.into_iter().nth(active) {
        spans.extend(segment);
    }
    spans
}

/// Provider id (`zos`, `claude`, `chatgpt`, `openrouter`) that serves the
/// chat's model. Under Gate it is the one serving Gate's next pick, read
/// from the route label, e.g. `claude-sonnet-4-6 (claude plan)`.
fn current_provider(app: &App) -> Option<&str> {
    if app.current_model() == "gate" {
        let (_, backend) = app.model_route()?.rsplit_once('(')?;
        return match backend.split_whitespace().next()?.trim_end_matches(')') {
            "cloud" => Some("zos"),
            id => Some(id),
        };
    }
    app.current_model_option()?.provider.as_deref()
}

/// `high`: the thinking level pinned for every turn, brighter than
/// `auto`, when each model picks its own. Empty until the kernel reports
/// the model.
pub(super) fn thinking_indicator_spans<'a>(app: &App, theme: &Theme) -> Vec<Span<'a>> {
    if app.current_model().is_empty() {
        return Vec::new();
    }
    let (level, color) = app
        .thinking()
        .map_or(("auto", theme.colors.muted), |level| {
            (level, theme.colors.foreground)
        });
    vec![Span::styled(level.to_owned(), Style::default().fg(color))]
}

/// `ASK`: the approval level, the footer's button that opens the
/// approval dropdown. Empty until the kernel reports it.
pub(super) fn approval_indicator_spans<'a>(app: &App, theme: &Theme) -> Vec<Span<'a>> {
    let Some(level) = app.approval() else {
        return Vec::new();
    };
    let color = match level {
        ApprovalLevel::Ask => theme.colors.muted,
        ApprovalLevel::Yolo | ApprovalLevel::Strict => theme.colors.foreground,
    };
    vec![Span::styled(
        approval_label(level),
        Style::default().fg(color),
    )]
}

/// `Opus 5.5`: the model, or `GATE` when Gate picks it. Empty until the
/// kernel reports it. A Claude model's label drops its `Claude `
/// ([`short_model_label`]).
pub(super) fn model_indicator_spans<'a>(app: &'a App, theme: &Theme) -> Vec<Span<'a>> {
    let mut spans = Vec::new();
    if app.current_model().is_empty() {
        return spans;
    }
    if app.current_model() == "gate" {
        spans.push(Span::styled(
            "GATE",
            Style::default().fg(theme.colors.foreground),
        ));
        return spans;
    }
    let label = app
        .current_model_option()
        .map_or_else(|| app.current_model(), |m| short_model_label(&m.label));
    spans.push(Span::styled(label, Style::default().fg(theme.colors.muted)));
    spans
}
