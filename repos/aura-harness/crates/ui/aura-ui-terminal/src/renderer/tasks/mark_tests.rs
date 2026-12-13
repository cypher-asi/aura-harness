//! The marks TASKS rows draw: every path to done ends on the success dot,
//! while work not started and dropped work keep marks of their own.

use super::*;
use crate::components::{CellState, StatusDot};
use crate::events::{TodoProof, TodoState, TodoView};
use crate::view::ListItem;
use ratatui::style::Color;
use ratatui::text::Line;

/// The name row of `task` as the list draws it.
fn task_line(task: &TaskView, app: &App, theme: &Theme) -> Line<'static> {
    let icon = task_icon(task, false, app, theme);
    let mut item = ListItem::new(CellState::Normal, icon, "t");
    item.titles = vec!["t".to_string()];
    item.lines(40, theme).into_iter().next().unwrap()
}

/// The name row of `todo` as the list draws it.
fn todo_line(todo: &TodoView, theme: &Theme) -> Line<'static> {
    let icon = TaskMark::of_todo(todo).icon(theme);
    let mut item = ListItem::new(CellState::Normal, icon, &todo.content);
    item.titles = vec![todo.content.clone()];
    item.lines(40, theme).into_iter().next().unwrap()
}

/// The first mark a row draws, and its color.
fn first_mark(line: &Line<'_>) -> (String, Option<Color>) {
    line.spans
        .iter()
        .find(|span| !span.content.trim().is_empty())
        .map(|span| (span.content.trim().to_string(), span.style.fg))
        .unwrap_or_default()
}

/// A to-do reading `content`, in `state`, proved by `proof`.
fn todo(content: &str, state: TodoState, proof: Option<TodoProof>) -> TodoView {
    TodoView {
        id: None,
        content: content.to_string(),
        state,
        assignee: Some("RUS312".to_string()),
        task: None,
        blocked_by: None,
        ready: false,
        proof,
    }
}

/// The success dot as a row draws it.
fn success_dot(theme: &Theme) -> (String, Option<Color>) {
    let dot = StatusDot::Ok;
    (dot.glyph().to_string(), Some(dot.color(theme)))
}

/// Work not started yet is an empty box, in muted, and reads as pending.
#[test]
fn a_task_not_started_shows_an_empty_box() {
    let app = App::new();
    let theme = Theme::default();
    let task = TaskView {
        state: TaskState::Open,
        ..TaskView::default()
    };
    assert_eq!(
        first_mark(&task_line(&task, &app, &theme)),
        ("☐".to_string(), Some(theme.colors.muted))
    );
    assert_eq!(TaskMark::of_task(TaskState::Open, false).word(), "pending");
    let todo = todo("Wire the middleware", TodoState::Pending, None);
    assert_eq!(
        first_mark(&todo_line(&todo, &theme)),
        ("☐".to_string(), Some(theme.colors.muted))
    );
    assert_eq!(TaskMark::of_todo(&todo).word(), "pending");
}

/// Every path a to-do takes to done: what closed it, its state and the
/// proof it holds.
fn paths_to_done() -> Vec<(&'static str, TodoState, Option<TodoProof>)> {
    let shipped = TodoProof::Shipped {
        branches: vec!["aura/lease-rus312".to_string()],
    };
    let landed = TodoProof::Landed {
        merge: "abc123".to_string(),
    };
    let nothing_pushed = TodoProof::Reported {
        pushed: Some(Vec::new()),
    };
    let pushes_lost = TodoProof::Reported { pushed: None };
    vec![
        (
            "marked by its list's agent",
            TodoState::Completed,
            Some(TodoProof::Marked),
        ),
        (
            "reported, nothing pushed",
            TodoState::Completed,
            Some(nothing_pushed),
        ),
        ("reported and shipped", TodoState::Completed, Some(shipped)),
        (
            "landed by the merge queue",
            TodoState::Completed,
            Some(landed),
        ),
        (
            "reported, its pushes lost",
            TodoState::Completed,
            Some(pushes_lost),
        ),
        ("completed with no proof", TodoState::Completed, None),
        ("closed, superseded", TodoState::Closed, None),
    ]
}

/// However a to-do got to done, proved or only closed, its row shows the
/// filled success dot and says done: none of them shows a check. Items
/// waiting on the user, which the coordinator or the user closes, take
/// every path too.
#[test]
fn every_finished_todo_shows_the_success_dot() {
    let theme = Theme::default();
    let waited = TodoView::needs_you_content("Block direct pushes", "add the ruleset");
    let cases = paths_to_done()
        .into_iter()
        .flat_map(|(path, state, proof)| {
            [
                (path, todo("Watchdog restart", state, proof.clone())),
                (path, todo(&waited, state, proof)),
            ]
        });
    for (path, todo) in cases {
        assert_eq!(
            first_mark(&todo_line(&todo, &theme)),
            success_dot(&theme),
            "{path}"
        );
        assert_eq!(TaskMark::of_todo(&todo).word(), "done", "{path}");
    }
}

/// A completed or closed task shows the success dot and says done. A
/// dropped task or to-do keeps its muted barred circle and says cancelled,
/// so done and cancelled still look apart.
#[test]
fn every_finished_task_shows_the_success_dot_and_cancelled_stays_apart() {
    let app = App::new();
    let theme = Theme::default();
    let row = |state| {
        let task = TaskView {
            state,
            ..TaskView::default()
        };
        first_mark(&task_line(&task, &app, &theme))
    };
    for state in [TaskState::Completed, TaskState::Closed] {
        assert_eq!(row(state), success_dot(&theme), "{state:?}");
        assert_eq!(TaskMark::of_task(state, false).word(), "done", "{state:?}");
    }
    let cancelled = (
        crate::components::CANCELLED_MARK.to_string(),
        Some(theme.colors.muted),
    );
    assert_eq!(row(TaskState::Cancelled), cancelled);
    assert_eq!(
        TaskMark::of_task(TaskState::Cancelled, false).word(),
        "cancelled"
    );
    let dropped = todo("Drop the old lexer", TodoState::Cancelled, None);
    assert_eq!(first_mark(&todo_line(&dropped, &theme)), cancelled);
    assert_eq!(TaskMark::of_todo(&dropped).word(), "cancelled");
}
