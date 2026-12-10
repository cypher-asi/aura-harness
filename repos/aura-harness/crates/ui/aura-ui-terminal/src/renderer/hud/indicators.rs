//! The status line's parts about the chat's settings and health: the
//! approval level, the model, its thinking level, the two-letter slug of
//! the account serving the model (`CM` for Claude Max), and the alerts
//! for an API server that is down or a database that is offline.
//!
//! ```text
//! YOLO · Opus 5.5 · high · CM · API offline · 96% cached
//! ```

use crate::app::approval_label;
use crate::app::format::short_model_label;
use crate::{App, ApprovalLevel, Theme};
use aura_ui::account_slug::account_slug;
use ratatui::{style::Style, text::Span};

/// What the status line says while the local API server is down.
const API_OFFLINE: &str = "API offline";

/// `ASK`: the approval level, the footer's button that opens the
/// approval dropdown. Empty until the kernel reports it.
pub(super) fn approval_indicator_spans<'a>(app: &App, theme: &Theme) -> Vec<Span<'a>> {
    let Some(level) = app.approval() else {
        return Vec::new();
    };
    let color = match level {
        ApprovalLevel::Ask => theme.colors.muted,
        ApprovalLevel::Yolo | ApprovalLevel::Xyolo | ApprovalLevel::Strict => {
            theme.colors.foreground
        }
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
    let Some(label) = model_label(app) else {
        return Vec::new();
    };
    let color = if label == GATE {
        theme.colors.foreground
    } else {
        theme.colors.muted
    };
    vec![Span::styled(label, Style::default().fg(color))]
}

/// What the model's part reads, the label of the footer's model button:
/// `GATE`, or the model's short label. `None` until the kernel reports
/// the model.
pub(super) fn model_label(app: &App) -> Option<&str> {
    match app.current_model() {
        "" => None,
        "gate" => Some(GATE),
        id => Some(
            app.current_model_option()
                .map_or(id, |m| short_model_label(&m.label)),
        ),
    }
}

/// What the model's part reads while Gate picks the model.
const GATE: &str = "GATE";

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

/// `CM`: the two-letter slug ([`account_slug`]) of the account serving
/// the chat's model, `muted` as the model is, so it is never louder than
/// the model; the account's full label is left to Profile and Settings.
/// Empty until the kernel reports the model.
pub(super) fn account_indicator_spans<'a>(app: &App, theme: &Theme) -> Vec<Span<'a>> {
    if app.current_model().is_empty() {
        return Vec::new();
    }
    vec![Span::styled(
        account_slug(serving_account(app)),
        Style::default().fg(theme.colors.muted),
    )]
}

/// The alerts, each a part of its own: the Postgres sync's line while its
/// database is offline, in `warning`, and [`API_OFFLINE`] in `error` once
/// the API server has reported that it is down. A healthy app shows
/// neither.
pub(super) fn alert_parts<'a>(app: &'a App, theme: &Theme) -> Vec<Vec<Span<'a>>> {
    let mut parts = Vec::new();
    if app.api_down() {
        parts.push(vec![Span::styled(
            API_OFFLINE,
            Style::default().fg(theme.colors.error),
        )]);
    }
    if let Some(line) = app.db_sync() {
        parts.push(vec![Span::styled(
            line,
            Style::default().fg(theme.colors.warning),
        )]);
    }
    parts
}

/// The label of the account that serves the chat's model: `zID` for the
/// zID sign-in, a plan's label (`Claude Max 20x`), or `local` when signed
/// out. It follows the model as it changes; when no sign-in serves it (a
/// local model, say) the first one stands.
fn serving_account(app: &App) -> &str {
    // Each sign-in, tagged with the provider id it serves models for.
    let mut accounts: Vec<(&str, &str)> = Vec::new();
    if app.user().is_some() {
        accounts.push(("zid", "zID"));
    }
    for plan in app.plans() {
        accounts.push((plan.split_whitespace().next().unwrap_or_default(), plan));
    }
    let serving = current_provider(app).and_then(|provider| {
        accounts
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(provider))
    });
    serving
        .or_else(|| accounts.first())
        .map_or("local", |(_, label)| label)
}

/// Provider id (`zid`, `claude`, `chatgpt`, `openrouter`) that serves the
/// chat's model. Under Gate it is the one serving Gate's next pick, read
/// from the route label, e.g. `claude-sonnet-4-6 (claude plan)`.
fn current_provider(app: &App) -> Option<&str> {
    if app.current_model() == "gate" {
        let (_, backend) = app.model_route()?.rsplit_once('(')?;
        return match backend.split_whitespace().next()?.trim_end_matches(')') {
            "cloud" => Some("zid"),
            id => Some(id),
        };
    }
    app.current_model_option()?.provider.as_deref()
}
