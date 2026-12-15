//! A disposable desktop session: counts change without switching agents.
use super::fixtures::seed;
use super::support::snapshot;
use crate::shell::tests::stage;
use crate::shell::TICK;
use aura_ui::events::{TodoState, TodoView, UiCommand};

fn task(index: usize) -> TodoView {
    let title = format!("Task {index}");
    let content = if index < 8 {
        TodoView::needs_you_content(&title, "approve access")
    } else {
        title
    };
    TodoView {
        id: Some(index.to_string()),
        content,
        state: match index {
            0 | 12 | 13 => TodoState::InProgress,
            14 => TodoState::Completed,
            _ => TodoState::Pending,
        },
        blocked_by: (8..12).contains(&index).then(|| "0: Task 0".to_owned()),
        ready: false,
        proof: None,
        assignee: None,
        task: None,
    }
}

#[test]
fn mixed_drawer_recounts_tasks_when_work_stops_and_resumes() {
    let mut h = stage();
    seed(&mut h);
    h.shell.resized(crate::geom::Size::new(1720.0, 1000.0), 1.0);
    let mut tasks: Vec<_> = (0..15).map(task).collect();
    let mut render = |tasks: &[TodoView], name: &str, expected: &str| {
        h.apply([UiCommand::SetTodos(tasks.to_vec())]);
        for _ in 0..3 {
            h.pass(TICK);
        }
        let screen = h.screen();
        snapshot(name, &mut h);
        assert!(screen.contains(expected), "{screen}");
    };
    render(
        &tasks,
        "mixed-tasks",
        "2 active · 8 waiting on you · 4 blocked",
    );
    tasks[12].state = TodoState::Completed;
    tasks[13].state = TodoState::Pending;
    tasks[13].ready = true;
    render(
        &tasks,
        "idle-tasks",
        "0 active · 8 waiting on you · 4 blocked · 1 ready",
    );
    tasks[0].content = "Task 0".into();
    render(
        &tasks,
        "resumed-tasks",
        "1 active · 7 waiting on you · 4 blocked · 1 ready",
    );
}
