//! The app's own header bar across the top: the title at the left, the
//! sign-in status and the hamburger button that shows or hides the right
//! column at the right, and the model and thinking indicators the HUD
//! shares.

use super::*;

/// Columns of the header's hamburger button: a space, then its glyph in
/// the header's last column, where the text there always ends.
const SIDE_TOGGLE_WIDTH: u16 = 2;

/// The hamburger button's glyph. A front end that draws the chrome
/// leaves the cells blank and draws its own.
const SIDE_TOGGLE_GLYPH: &str = crate::Icon::Menu.fallback();

/// Render the header bar: the title on the left, the sign-in status and
/// the hamburger button that shows or hides the right column on the right.
pub(super) fn render_header(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let toggle = (area.width >= 40 && area.height > 0).then(|| {
        Rect::new(
            area.right() - SIDE_TOGGLE_WIDTH,
            area.y,
            SIDE_TOGGLE_WIDTH,
            1,
        )
    });
    app.set_side_toggle_area(toggle);
    if let Some(cell) = toggle {
        if !app.host_chrome() {
            let style = if app.hover() == Some(crate::app::HoverTarget::SideToggle) {
                Style::default()
                    .bg(theme.colors.surface_hover)
                    .fg(theme.colors.foreground)
            } else {
                Style::default().fg(theme.colors.muted)
            };
            let buf = frame.buffer_mut();
            buf.set_style(cell, style);
            buf.set_string(cell.x + 1, cell.y, SIDE_TOGGLE_GLYPH, style);
        }
    }
    // The status keeps a column of space from the button.
    let area = Rect {
        width: area
            .width
            .saturating_sub(toggle.map_or(0, |cell| cell.width + 1)),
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

/// `high thinking`: the thinking level pinned for every turn, brighter
/// than `auto thinking`, when each model picks its own. Empty until the
/// kernel reports the model.
pub(super) fn thinking_indicator_spans<'a>(app: &App, theme: &Theme) -> Vec<Span<'a>> {
    if app.current_model().is_empty() {
        return Vec::new();
    }
    let (level, color) = app
        .thinking()
        .map_or(("auto", theme.colors.muted), |level| {
            (level, theme.colors.foreground)
        });
    vec![Span::styled(
        format!("{level} thinking"),
        Style::default().fg(color),
    )]
}

/// `ASK · qwen3:4b`: the approval level, then the model, or `GATE` when
/// Gate picks it. Each is left out until the kernel reports it.
pub(super) fn model_indicator_spans<'a>(app: &'a App, theme: &Theme) -> Vec<Span<'a>> {
    let mut spans = Vec::new();
    let separator = || Span::styled(" · ", Style::default().fg(theme.colors.faint));
    if let Some(level) = app.approval() {
        let (label, color) = match level {
            ApprovalLevel::Yolo => ("YOLO", theme.colors.foreground),
            ApprovalLevel::Ask => ("ASK", theme.colors.muted),
            ApprovalLevel::Strict => ("STRICT", theme.colors.foreground),
        };
        spans.push(Span::styled(label, Style::default().fg(color)));
    }
    if app.current_model().is_empty() {
        return spans;
    }
    if !spans.is_empty() {
        spans.push(separator());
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
        .map_or_else(|| app.current_model(), |m| m.label.as_str());
    spans.push(Span::styled(label, Style::default().fg(theme.colors.muted)));
    spans
}
