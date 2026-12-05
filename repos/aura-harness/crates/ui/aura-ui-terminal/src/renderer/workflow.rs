//! An open workflow on screen: its canvas in the chat column's body, and
//! in the right column its run history, a run's log or the selected
//! node's settings.
//!
//! ```text
//!  RUNS                          LOG · run 3
//!  ●  schedule 09:00     2m 05s  ● ◆ RUS12  rust-engineer  1m 40s
//!     3h ago                        in: the PR list · out: 2 reviews
//!  ●  webhook /deploy       12s     open chat
//! ```

use super::chrome::render_body_block;
use super::panel_themes::PanelThemes;
use crate::app::workflow::WorkflowPanel;
use crate::app::{OpenWorkflow, PanelLink};
use crate::canvas::term::{self, subtitle, title};
use crate::canvas::{duration, Node, NodeKind, Placement};
use crate::components::{cell_style, detail_row, list_primary, CellState};
use crate::{App, Theme};
use chrono::{Local, TimeZone};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

/// Draw the open workflow: the agents panel as ever, its canvas in the
/// chat column and its panel in the whole right column, each with its
/// panel's theme. Returns where the canvas was drawn.
pub(super) fn render_workflow_screen(
    frame: &mut Frame,
    (swarm, chat, right): (Option<Rect>, Rect, Option<Rect>),
    app: &mut App,
    themes: &PanelThemes,
) -> Rect {
    let areas = crate::app::PanelAreas {
        swarm,
        chat: Some(chat),
        sandbox: right,
        ..crate::app::PanelAreas::default()
    };
    app.set_panel_areas(areas);
    if let Some(swarm) = swarm {
        super::agents::render_agents_panel(frame, swarm, app, &themes.left);
    }
    render_workflow_canvas(frame, chat, app, &themes.main);
    if let Some(right) = right {
        render_workflow_panel(frame, right, app, &themes.side);
    }
    chat
}

/// Draw the open workflow's canvas into the chat column's `area`.
/// Returns whether one is open.
pub(super) fn render_workflow_canvas(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
) -> bool {
    let hosted = app.host_canvas();
    let icons = app.host_icons();
    let Some(workflow) = app.open_workflow_mut() else {
        return false;
    };
    let Some(body) = render_body_block(frame, area, false, theme) else {
        return true;
    };
    workflow.editor.view.area = body;
    let bounds = workflow.editor.index().bounds();
    workflow.editor.view.clamp(bounds);
    workflow.hosted = hosted.then_some(body);
    if hosted {
        // Blank and marked: the front end draws the canvas where nothing
        // is drawn over these cells (`App::hosted_workflow`).
        let buffer = frame.buffer_mut();
        for y in body.top()..body.bottom() {
            for x in body.left()..body.right() {
                if let Some(cell) = buffer.cell_mut((x, y)) {
                    cell.reset();
                    cell.set_skip(true);
                }
            }
        }
    } else {
        let run = workflow.shown_run().cloned();
        let status = move |node: &Node| run.as_ref().and_then(|run| run.status_of(&node.id));
        term::draw(frame.buffer_mut(), &workflow.editor, &status, theme);
    }
    let bar =
        super::workflow_run_bar::render_run_bar(frame.buffer_mut(), body, workflow, theme, icons);
    if let Some(notice) = &workflow.notice {
        // On the canvas's top row, over whatever is there but the run
        // bar: it matters more.
        let style = Style::default()
            .fg(theme.colors.warning)
            .bg(theme.colors.background);
        let text = format!(" {notice} ");
        frame
            .buffer_mut()
            .set_stringn(body.x, body.y, &text, usize::from(bar - body.x), style);
    }
    true
}

/// Draw the open workflow's panel into the right column's `area`.
/// Returns whether one is open.
pub(super) fn render_workflow_panel(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
) -> bool {
    let now_ms = now_ms();
    let Some(workflow) = app.open_workflow_mut() else {
        return false;
    };
    let Some(body) = render_body_block(frame, area, false, theme) else {
        return true;
    };
    let width = usize::from(body.width);
    workflow.links.clear();
    let lines = match workflow.panel {
        WorkflowPanel::History => history_lines(workflow, (width, now_ms), theme),
        WorkflowPanel::Log { run } => log_lines(workflow, run, (body, now_ms), theme),
        WorkflowPanel::Settings => {
            let mut lines = settings_lines(workflow, theme);
            secret_lines(workflow, (&mut lines, body.x), theme);
            lines
        }
    };
    let rows = Rect {
        y: body.y + 1,
        height: body.height.saturating_sub(1),
        ..body
    };
    let total = lines.len().saturating_sub(1);
    workflow.panel_scroll = workflow
        .panel_scroll
        .min(total.saturating_sub(usize::from(rows.height)));
    workflow.panel_rows = Some(rows);
    let mut shown = vec![lines[0].clone()];
    shown.extend(lines.into_iter().skip(1 + workflow.panel_scroll));
    let scroll = workflow.panel_scroll;
    workflow.links.retain_mut(|(at, _)| {
        // Counted from the first line under the heading.
        let row = usize::from(at.y).saturating_sub(1);
        if row < scroll || row - scroll >= usize::from(rows.height) {
            return false;
        }
        at.y = rows.y + u16::try_from(row - scroll).unwrap_or(0);
        true
    });
    frame.render_widget(Paragraph::new(shown), body);
    true
}

/// What the webhook secret's buttons say.
pub(super) const COPY_SECRET: &str = "[ copy secret ]";
pub(super) const REGENERATE_SECRET: &str = "[ regenerate secret ]";
/// The warning under a webhook secret shown.
pub(super) const SHOWN_ONCE: &str =
    "Shown once: only its hash is kept. Copy it now; it can't be shown again.";

/// A webhook ignition's secret, under its settings: the URL and the
/// secret with a copy button and the warning while the core's one telling
/// of it is at hand, and always the button that makes a new one. Each
/// button's cells go in the workflow's links, as rows among `lines`.
fn secret_lines(
    workflow: &mut OpenWorkflow,
    (lines, left): (&mut Vec<Line<'static>>, u16),
    theme: &Theme,
) {
    if !crate::app::workflow::webhook_selected(workflow) {
        return;
    }
    let muted = Style::default().fg(theme.colors.muted);
    let button = Style::default().fg(theme.colors.list_primary);
    let mut push_button = |lines: &mut Vec<Line<'static>>, label: &'static str, link| {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(label, button),
        ]));
        let row = u16::try_from(lines.len() - 1).unwrap_or(u16::MAX);
        let width = u16::try_from(label.len()).unwrap_or(0);
        workflow
            .links
            .push((Rect::new(left + 2, row, width, 1), link));
    };
    lines.push(Line::raw(""));
    match workflow.secret.clone() {
        Some(secret) => {
            let value = Style::default().fg(theme.colors.list_primary);
            lines.push(Line::from(vec![
                Span::styled(format!("  {:<10}", "url"), muted),
                Span::styled(secret.url, value),
            ]));
            lines.push(Line::from(vec![
                Span::styled(format!("  {:<10}", "secret"), muted),
                Span::styled(secret.secret, value),
            ]));
            let warning = Style::default().fg(theme.colors.warning);
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(SHOWN_ONCE, warning),
            ]));
            push_button(lines, COPY_SECRET, PanelLink::CopySecret);
        }
        None => {
            let said = "Its secret was shown once, when it was made.";
            lines.push(Line::from(vec![Span::raw("  "), Span::styled(said, muted)]));
        }
    }
    push_button(lines, REGENERATE_SECRET, PanelLink::RegenerateSecret);
}

/// What a run log's link to an agent's chat says.
pub(super) const OPEN_CHAT: &str = "open chat";

/// The time now, in Unix milliseconds.
fn now_ms() -> u64 {
    u64::try_from(Local::now().timestamp_millis()).unwrap_or(0)
}

/// When `ms` was, as the shared relative time says it.
fn ago(ms: u64, now_ms: u64) -> String {
    let at = |ms: u64| {
        Local
            .timestamp_millis_opt(i64::try_from(ms).unwrap_or(0))
            .single()
    };
    match (at(ms), at(now_ms)) {
        (Some(then), Some(now)) => crate::components::relative_time(&then, &now),
        _ => String::new(),
    }
}

fn heading(text: &str, theme: &Theme) -> Line<'static> {
    let style = Style::default().fg(theme.colors.muted);
    Line::from(Span::styled(format!(" {text}"), style))
}

/// Every run, newest first: its dot, ignition and duration, and when it
/// started under it.
fn history_lines(
    workflow: &OpenWorkflow,
    (width, now_ms): (usize, u64),
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = vec![heading(&format!("RUNS \u{b7} {}", workflow.name), theme)];
    if workflow.runs.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No runs yet",
            Style::default().fg(theme.colors.muted),
        )));
    }
    for (at, run) in workflow.runs.iter().enumerate() {
        let state = CellState::of(at == workflow.selected_run, false);
        let cell = cell_style(theme, state, list_primary(theme));
        let fill = cell
            .bg
            .map_or_else(Style::default, |bg| Style::default().bg(bg));
        let took = duration(run.seconds(now_ms));
        let room = width.saturating_sub(6 + took.len());
        let name: String = run.ignition.chars().take(room).collect();
        let pad = width.saturating_sub(5 + name.chars().count() + took.len());
        lines.push(Line::from(vec![
            Span::styled("  ", fill),
            run.status.dot().span(theme).patch_style(fill),
            Span::styled("  ", fill),
            Span::styled(name, fill.patch(cell.text)),
            Span::styled(" ".repeat(pad), fill),
            Span::styled(format!("{took} "), fill.fg(cell.time)),
        ]));
        let when = ago(run.started_ms, now_ms);
        lines.push(detail_row(width, "", &when, (cell.bg, cell.text), theme));
    }
    lines
}

/// Run `run`'s steps in the order they ran: each one's dot, agent code
/// and kind, and how long it took; then what it was given and gave, and
/// a link to the agent's chat.
fn log_lines(
    workflow: &mut OpenWorkflow,
    run: usize,
    (body, now_ms): (Rect, u64),
    theme: &Theme,
) -> Vec<Line<'static>> {
    let width = usize::from(body.width);
    let Some(run) = workflow.runs.get(run).cloned() else {
        return vec![heading("LOG", theme)];
    };
    let mut lines = vec![heading(&format!("LOG \u{b7} {}", run.ignition), theme)];
    let muted = Style::default().fg(theme.colors.muted);
    for step in &run.steps {
        let kind = workflow
            .editor
            .graph()
            .node(&step.node)
            .map(title)
            .unwrap_or_default();
        let took = duration(
            step.ended_ms
                .unwrap_or(now_ms)
                .saturating_sub(step.started_ms)
                / 1000,
        );
        lines.push(Line::from(vec![
            Span::raw("  "),
            step.status.dot().span(theme),
            Span::styled(
                format!(" {} ", step.agent_code),
                Style::default().fg(theme.colors.list_primary),
            ),
            Span::styled(format!("{kind}  {took}"), muted),
        ]));
        let started = ago(step.started_ms, now_ms);
        let summary = format!(
            "{started} \u{b7} in: {} \u{b7} out: {}",
            step.inputs, step.outputs
        );
        lines.push(detail_row(width, "", &summary, (None, muted), theme));
        let link = Style::default()
            .fg(theme.colors.muted)
            .add_modifier(Modifier::UNDERLINED);
        lines.push(Line::from(vec![
            Span::raw("     "),
            Span::styled(OPEN_CHAT, link),
        ]));
        // Its line's place among the lines; drawing puts it on screen.
        let row = u16::try_from(lines.len() - 1).unwrap_or(u16::MAX);
        let width = u16::try_from(OPEN_CHAT.len()).unwrap_or(0);
        workflow.links.push((
            Rect::new(body.x + 5, row, width, 1),
            PanelLink::Agent(step.agent_id.clone()),
        ));
    }
    lines
}

/// The selected node's settings.
fn settings_lines(workflow: &OpenWorkflow, theme: &Theme) -> Vec<Line<'static>> {
    let Some(node) = workflow.editor.selected_node() else {
        return vec![heading("NODE", theme)];
    };
    let mut lines = vec![heading(&format!("NODE \u{b7} {}", title(node)), theme)];
    let field = |label: &str, value: String| {
        Line::from(vec![
            Span::styled(
                format!("  {label:<10}"),
                Style::default().fg(theme.colors.muted),
            ),
            Span::styled(value, Style::default().fg(theme.colors.list_primary)),
        ])
    };
    match &node.kind {
        NodeKind::Ignition(trigger) => {
            lines.push(field("kind", "ignition".to_string()));
            lines.push(field("trigger", trigger.label().to_string()));
            lines.push(field(setting_label(trigger), trigger.setting().to_string()));
        }
        NodeKind::Agent(step) => {
            let placement = match step.placement {
                Placement::Cloud => subtitle(node),
                Placement::Local => "local".to_string(),
            };
            lines.push(field("kind", "agent".to_string()));
            lines.push(field("agent", step.definition.clone()));
            lines.push(field("prompt", step.prompt.clone()));
            lines.push(field("inputs", step.inputs.clone()));
            lines.push(field("placement", placement));
            lines.push(field(
                "model",
                step.model.clone().unwrap_or_else(|| "default".to_string()),
            ));
            let timeout = step
                .timeout_s
                .map_or_else(|| "none".to_string(), |s| duration(u64::from(s)));
            lines.push(field("timeout", timeout));
        }
    }
    lines
}

const fn setting_label(trigger: &crate::canvas::Trigger) -> &'static str {
    match trigger {
        crate::canvas::Trigger::Schedule { .. } => "schedule",
        crate::canvas::Trigger::Webhook { .. } => "path",
        crate::canvas::Trigger::Event { .. } => "stream",
        crate::canvas::Trigger::Manual => "starts",
    }
}
