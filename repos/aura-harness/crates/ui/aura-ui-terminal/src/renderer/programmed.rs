//! A programmed agent's instance panel over the chat
//! (`DetailView::Instance`), from its row in AGENTS or MEMBERS:
//!
//! ```text
//! SUPERVISOR                       SUP1 · PROGRAMMED · THIS COMPUTER
//!   Starts the desktop app again after a crash, or after a freeze.
//!   State     running
//!   Where     this computer
//!   Started   09:12 · 3 h ago
//!   Now       Watching the app
//!
//! RECENT
//!   08:40  Started the app again after it froze, 2 s later
//!
//! LOG
//!   /home/me/.aura/logs/swarm.jsonl
//! ```

use super::header::HeaderInfo;
use crate::components::{Info, Value};
use crate::events::{InstanceState, ProgrammedInstance};
use crate::{App, Theme};
use ratatui::text::Line;

/// The chat panel's header over the panel of the instance `code`: its
/// agent's name, and its code, kind and place.
pub(super) fn instance_header(
    app: &App,
    code: &str,
    theme: &Theme,
) -> (String, Option<HeaderInfo>) {
    let Some(instance) = app.programmed_instance(code) else {
        return (code.to_string(), None);
    };
    let place = instance.place.label();
    let info = HeaderInfo {
        text: format!("{code} · programmed · {place}").to_uppercase(),
        short: code.to_string(),
        color: theme.colors.muted,
    };
    (instance.agent.name().to_uppercase(), Some(info))
}

/// The panel's lines for the instance `code`, `width` columns wide, at
/// `now_ms`.
pub(super) fn instance_lines(
    app: &App,
    code: &str,
    width: u16,
    now_ms: u64,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut info = Info::new(usize::from(width), theme);
    let Some(instance) = app.programmed_instance(code) else {
        info.section(code, None);
        info.text("It no longer runs.", Value::Quiet);
        return info.into_lines();
    };
    facts(&mut info, instance, now_ms);
    info.section("RECENT", None);
    if instance.recent.is_empty() {
        info.none();
    }
    for event in instance.recent.iter().rev() {
        info.item(&format!("{}  {}", clock(event.at_ms), event.text), None);
    }
    info.section("LOG", None);
    match &instance.log {
        Some(log) => info.text(log, Value::Plain),
        None => info.none(),
    }
    info.into_lines()
}

/// What the instance is and how it stands.
fn facts(info: &mut Info<'_>, instance: &ProgrammedInstance, now_ms: u64) {
    info.section(&instance.label.to_uppercase(), None);
    info.text(instance.agent.description(), Value::Plain);
    let state = match instance.state {
        InstanceState::Stuck => Value::Error,
        InstanceState::Stopped => Value::Quiet,
        InstanceState::Running | InstanceState::Idle => Value::Plain,
    };
    info.fact("State", instance.state.label(), state);
    info.fact("Where", instance.place.label(), Value::Plain);
    if let Some(started) = instance.started_ms {
        let ago = super::channel_queue::in_flight::span(
            i64::try_from(now_ms.saturating_sub(started) / 1000).unwrap_or(i64::MAX),
        );
        let text = format!("{} · {ago} ago", clock(started));
        info.fact("Started", &text, Value::Plain);
    }
    if !instance.title.is_empty() {
        info.fact("Now", &instance.title, Value::Plain);
    }
    if let Some(error) = &instance.error {
        info.fact("Error", error, Value::Error);
    }
}

/// `at_ms` (Unix milliseconds) as local `HH:MM`.
fn clock(at_ms: u64) -> String {
    i64::try_from(at_ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}
