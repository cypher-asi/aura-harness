//! TASKS styled like MEMBERS: two rows per task, to-do and item (its line,
//! then who does it and how it stands), the newest task first, and the
//! highlight kept on its task when the order changes.

use super::*;

fn at(ms: u64, mut task: TaskView) -> TaskView {
    task.updated_ms = ms;
    task
}

#[test]
fn tasks_list_newest_first_and_the_highlight_keeps_its_task() {
    let older = at(1_000, part("old", "lead", TaskState::Completed));
    let newer = at(5_000, part("new", "lead", TaskState::Running));
    let list = list_of(Vec::new(), vec![older.clone(), newer.clone()]);
    let tasks: Vec<String> = shape(&list)
        .into_iter()
        .filter(|row| row.trim_start().starts_with('@'))
        .collect();
    let order: Vec<&str> = tasks.iter().map(|r| r.trim()).collect();
    assert_eq!(order, ["@new", "@old"], "{:?}", shape(&list));

    // The highlight is on `old`; a newer update of it moves it to the top,
    // and the highlight goes with it.
    let mut app = app_on_tasks(Vec::new(), vec![older.clone(), newer.clone()]);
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
fn every_task_and_todo_takes_two_screen_rows_and_headings_one() {
    let list = list_of(
        vec![plan("auth", &[Todo, Done])],
        vec![part("t1", "lead", TaskState::Running)],
    );
    for (i, row) in list.rows().iter().enumerate() {
        let expected = match row {
            TaskRow::Day { .. } | TaskRow::Plan { .. } | TaskRow::Round { .. } => 1,
            _ => 2,
        };
        assert_eq!(row.lines(), expected, "{:?}", shape(&list)[i]);
    }
    let total: usize = list.rows().iter().map(|row| row.lines()).sum();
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
