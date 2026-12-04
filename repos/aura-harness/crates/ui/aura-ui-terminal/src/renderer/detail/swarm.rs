//! The swarm's own view over the chat panel (`DetailView::Swarm`): what a
//! click on SWARM's canvas opened, a task, an agent, main or the archived
//! agents, as label and value rows. Its rows unfold over the shared fold
//! motion as it opens.
//!
//! ```text
//! State     running
//! Agent     rust-engineer #372
//! Plan      .aura/plans/swarm.plan.md
//!
//! ITEMS
//!   ✓ pin the graph's hash
//!   ◐ extract the viewport
//! ```

use super::super::header::HeaderInfo;
use crate::app::swarm::open::{SwarmDetail, SwarmItem};
use crate::components::truncate_record_info;
use crate::design::{heading_text, item_text};
use crate::events::{AgentSummary, MergeEntryView, MergeStateView, TaskState, TaskView, TodoState};
use crate::{App, Theme};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// Columns of a row's label.
const LABEL: usize = 10;

/// The bar's title and info while the view is open.
pub(super) fn swarm_header(
    app: &App,
    detail: &SwarmDetail,
    theme: &Theme,
) -> (String, Option<HeaderInfo>) {
    let muted = theme.colors.muted;
    let status = |text: &str| HeaderInfo {
        text: text.to_uppercase(),
        short: String::new(),
        color: muted,
    };
    match &detail.item {
        SwarmItem::Task(id) => match task(app, id) {
            Some(task) => (
                format!("TASK {}", truncate_record_info(first_line(&task.title), 40)),
                Some(status(task_state(task.state))),
            ),
            None => ("TASK".into(), None),
        },
        SwarmItem::Agent(id) => match agent(app, id) {
            Some(agent) => (
                format!("AGENT {}", truncate_record_info(&agent.name, 40)),
                Some(status(agent_state(agent))),
            ),
            None => ("AGENT".into(), None),
        },
        SwarmItem::Main => (format!("MAIN {}", target(app)), None),
        SwarmItem::Archived => ("ARCHIVED AGENTS".into(), None),
        // Opened in their own views.
        SwarmItem::Entry(_) | SwarmItem::Runner => ("SWARM".into(), None),
    }
}

/// The view's rows, as many as it has unfolded at the frame's time.
pub(super) fn swarm_lines(app: &App, detail: &SwarmDetail, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = match &detail.item {
        SwarmItem::Task(id) => task(app, id).map_or_else(gone, |task| task_lines(task, theme)),
        SwarmItem::Agent(id) => {
            agent(app, id).map_or_else(gone, |agent| agent_lines(app, agent, theme))
        }
        SwarmItem::Main => main_lines(app, theme),
        SwarmItem::Archived => archived_lines(app, theme),
        SwarmItem::Entry(_) | SwarmItem::Runner => Vec::new(),
    };
    let unfolded = detail.unfolded(app.frame_now());
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let shown = ((lines.len() as f32) * unfolded).ceil() as usize;
    lines.truncate(shown.max(1));
    lines
}

fn gone() -> Vec<Line<'static>> {
    vec![Line::from("No longer in the swarm.")]
}

fn row(label: &str, value: impl Into<String>, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{label:<LABEL$}"),
            Style::default().fg(theme.colors.muted),
        ),
        Span::styled(value.into(), item_text(theme)),
    ])
}

fn heading(text: &str, theme: &Theme) -> [Line<'static>; 2] {
    [
        Line::default(),
        Line::from(Span::styled(text.to_string(), heading_text(theme))),
    ]
}

fn item(glyph: &str, text: String, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
        Span::styled(format!("{glyph} "), Style::default().fg(theme.colors.muted)),
        Span::styled(text, item_text(theme)),
    ])
}

fn task_lines(task: &TaskView, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![
        row("Task", first_line(&task.title), theme),
        row("State", task_state(task.state), theme),
        row("Agent", task.agent_name.clone(), theme),
    ];
    if let Some(plan) = &task.plan {
        lines.push(row("Plan", plan.clone(), theme));
    }
    if let Some(todo) = &task.plan_todo {
        lines.push(row("Todo", todo.clone(), theme));
    }
    if let Some(summary) = task
        .summary
        .as_deref()
        .filter(|summary| !summary.is_empty())
    {
        lines.extend(heading("SUMMARY", theme));
        lines.extend(summary.lines().map(|line| Line::from(line.to_string())));
    }
    if !task.items.is_empty() {
        lines.extend(heading("ITEMS", theme));
        for todo in &task.items {
            lines.push(item(todo_glyph(todo.state), todo.content.clone(), theme));
        }
    }
    lines
}

fn agent_lines(app: &App, agent: &AgentSummary, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![
        row("Agent", agent.name.clone(), theme),
        row("Code", agent.code.clone().unwrap_or_default(), theme),
        row("State", agent_state(agent), theme),
    ];
    if let Some(definition) = &agent.definition {
        lines.push(row("Kind", definition.clone(), theme));
    }
    if let Some(error) = &agent.error {
        lines.push(row("Error", error.clone(), theme));
    }
    let tasks: Vec<&TaskView> = app
        .task_list()
        .tasks()
        .iter()
        .filter(|task| task.agent_id == agent.id)
        .collect();
    if !tasks.is_empty() {
        lines.extend(heading("TASKS", theme));
        for task in tasks {
            let text = format!("{} · {}", first_line(&task.title), task_state(task.state));
            lines.push(item("•", text, theme));
        }
    }
    let merges: Vec<&MergeEntryView> = entries(app)
        .iter()
        .filter(|entry| {
            entry
                .agent
                .as_deref()
                .and_then(|label| app.agent_link_target(label))
                .as_deref()
                == Some(agent.id.as_str())
        })
        .collect();
    if !merges.is_empty() {
        lines.extend(heading("MERGES", theme));
        for entry in merges {
            let text = format!(
                "{} {} · {}",
                entry.id,
                entry.branch,
                entry.state.label().to_lowercase()
            );
            lines.push(item("•", text, theme));
        }
    }
    lines
}

fn main_lines(app: &App, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![row("Branch", target(app), theme)];
    if let Some(queue) = app.open_channel_queue() {
        lines.push(row("Repo", queue.repo.clone(), theme));
        if let Some(broken) = &queue.broken {
            lines.push(row("Broken", broken.clone(), theme));
        }
    }
    let mut merged: Vec<&MergeEntryView> = entries(app)
        .iter()
        .filter(|entry| entry.state == MergeStateView::Merged)
        .collect();
    merged.sort_by_key(|entry| {
        std::cmp::Reverse(entry.finished_at.as_deref().unwrap_or(entry.changed()))
    });
    lines.extend(heading("RECENT COMMITS", theme));
    if merged.is_empty() {
        lines.push(item("·", "none yet".into(), theme));
    }
    for entry in merged {
        let sha = entry.merged.as_deref().unwrap_or(&entry.head);
        let by = entry.agent.as_deref().unwrap_or("");
        lines.push(item(
            "✓",
            format!("{sha} {} {by}", entry.branch)
                .trim_end()
                .to_string(),
            theme,
        ));
    }
    lines
}

fn archived_lines(app: &App, theme: &Theme) -> Vec<Line<'static>> {
    let archived = app
        .open_channel()
        .map_or(&[][..], |channel| channel.archived_members.as_slice());
    let mut lines = vec![row("Archived", archived.len().to_string(), theme)];
    lines.extend(heading("AGENTS", theme));
    for agent in archived.iter().rev() {
        let code = agent.code.as_deref().unwrap_or("");
        lines.push(item(
            "○",
            format!("{} {code}", agent.name).trim_end().to_string(),
            theme,
        ));
    }
    lines
}

fn task<'a>(app: &'a App, id: &str) -> Option<&'a TaskView> {
    app.task_list().tasks().iter().find(|task| task.id == id)
}

fn agent<'a>(app: &'a App, id: &str) -> Option<&'a AgentSummary> {
    let channel = app.open_channel()?;
    channel
        .members
        .iter()
        .chain(&channel.archived_members)
        .find(|agent| agent.id == id)
}

fn entries(app: &App) -> &[MergeEntryView] {
    app.open_channel_queue().map_or(&[], |queue| &queue.entries)
}

fn target(app: &App) -> String {
    app.open_channel_queue()
        .map(|queue| queue.target.clone())
        .filter(|target| !target.is_empty())
        .unwrap_or_else(|| "main".into())
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("")
}

const fn todo_glyph(state: TodoState) -> &'static str {
    match state {
        TodoState::Pending => "○",
        TodoState::InProgress => "◐",
        TodoState::Completed => "✓",
        TodoState::Cancelled | TodoState::Closed => "·",
    }
}

const fn task_state(state: TaskState) -> &'static str {
    match state {
        TaskState::Running => "running",
        TaskState::Open => "open",
        TaskState::Completed => "completed",
        TaskState::Failed => "failed",
        TaskState::Cancelled => "cancelled",
        TaskState::Closed => "closed",
    }
}

fn agent_state(agent: &AgentSummary) -> &'static str {
    if agent.archived_at_ms.is_some() {
        "archived"
    } else if agent.error.is_some() {
        "stopped"
    } else if agent.running {
        "working"
    } else {
        "idle"
    }
}
