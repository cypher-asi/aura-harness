//! TASKS styled like MEMBERS: a task, to-do or item takes its title's
//! rows, then one saying who does it and how it stands; the newest task
//! first, and the highlight kept on its task when the order changes.

use super::*;

fn at(ms: u64, mut task: TaskView) -> TaskView {
    task.updated_ms = ms;
    task
}

#[test]
fn tasks_list_newest_first_and_the_highlight_keeps_its_task() {
    let older = at(1_000, part("old", "lead", TaskState::Completed));
    let newer = at(5_000, part("new", "lead", TaskState::Running));
    let mut list = list_of(Vec::new(), vec![older.clone(), newer.clone()]);
    list.open_every_plan();
    let tasks: Vec<String> = shape(&list)
        .into_iter()
        .filter(|row| row.trim_start().starts_with('@'))
        .collect();
    let order: Vec<&str> = tasks.iter().map(|r| r.trim()).collect();
    assert_eq!(order, ["@new", "@old"], "{:?}", shape(&list));

    // The highlight is on `old`; a newer update of it moves it to the top,
    // and the highlight goes with it.
    let mut app = app_on_tasks(Vec::new(), vec![older.clone(), newer.clone()]);
    app.task_list.open_every_plan();
    let old = shape(app.task_list())
        .iter()
        .position(|row| row.trim() == "@old")
        .unwrap();
    app.task_list.select(old);
    let moved = at(9_000, older);
    app.process_command(UiCommand::SetTasks(vec![newer, moved]));
    assert_eq!(selected_shape(&app).trim(), "@old", "still on its task");
}

#[test]
fn short_tasks_take_three_screen_rows_todos_two_and_headings_one() {
    let mut list = list_of(
        vec![plan("auth", &[Todo, Done])],
        vec![part("t1", "lead", TaskState::Running)],
    );
    list.open_every_plan();
    for (i, row) in list.rows().iter().enumerate() {
        let expected = match row {
            TaskRow::Day { .. } | TaskRow::Plan { .. } | TaskRow::Round { .. } => 1,
            TaskRow::Task { .. } => 3,
            _ => 2,
        };
        for line in 0..expected {
            assert_eq!(list.row_at_line(i, line), Some(i), "{row:?} line {line}");
        }
        assert_eq!(list.lines_of(*row), expected, "{:?}", shape(&list)[i]);
    }
    let total: usize = list.rows().iter().map(|&row| list.lines_of(row)).sum();
    assert_eq!(list.total_lines(), total);
    // A line maps back to its row: both rows of an item are that item.
    let item = list
        .rows()
        .iter()
        .position(|row| matches!(row, TaskRow::Todo { .. }))
        .unwrap();
    let top = list.line_of(item);
    assert_eq!(list.row_at_line(0, top), Some(item));
    assert_eq!(list.row_at_line(0, top + 1), Some(item), "its detail row");
}

#[test]
fn a_long_title_wraps_over_more_rows_and_each_of_them_is_its_item() {
    let mut long = plan("auth", &[Todo, Todo]);
    long.todos[0].content =
        "Wire the login handler into the session middleware and the logout route".into();
    let mut list = list_of(vec![long], vec![part("t1", "lead", TaskState::Running)]);
    list.open_every_plan();
    let item = list
        .rows()
        .iter()
        .position(|row| matches!(row, TaskRow::Todo { todo: 0, .. }))
        .unwrap();
    let row = list.rows()[item];
    assert_eq!(list.lines_of(row), 2, "one row before the panel is drawn");
    list.set_width(32);
    let titles = list.title_rows(row);
    assert!(titles.len() > 1, "{titles:?}");
    assert_eq!(
        list.lines_of(row),
        titles.len() + 1,
        "the title, then its detail"
    );
    let next = list.rows()[item + 1];
    assert_eq!(
        list.title_rows(next).len(),
        1,
        "a short title keeps one row"
    );
    let top = list.line_of(item);
    for line in top..top + list.lines_of(row) {
        assert_eq!(list.row_at_line(0, line), Some(item), "line {line}");
    }
    assert_eq!(
        list.row_at_line(0, top + list.lines_of(row)),
        Some(item + 1)
    );
    let total: usize = list.rows().iter().map(|&row| list.lines_of(row)).sum();
    assert_eq!(list.total_lines(), total);
}
