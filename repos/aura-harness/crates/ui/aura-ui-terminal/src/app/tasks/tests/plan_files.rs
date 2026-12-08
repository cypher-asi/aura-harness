use super::*;
use crate::app::Pane;
use crossterm::event::{KeyCode, KeyEvent};

/// An app on the TASKS tab of a temp sandbox holding `.aura/plans/a.plan.md`.
fn app_with_plan_file(text: &str) -> (App, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".aura/plans")).unwrap();
    std::fs::write(dir.path().join(".aura/plans/a.plan.md"), text).unwrap();
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    app.show_side_tab(SidePanelTab::Tasks);
    (app, dir)
}

/// Pick Open plan from the menu of row `index`.
fn open_plan(app: &mut App, index: usize) {
    let row = app.task_list().rows()[index];
    app.run_task_item(MenuItem::OpenPlan, row);
}

/// The todo the open plan document is focused on.
fn open_plan_focus(app: &App) -> Option<usize> {
    let Some(DetailView::Plan(doc)) = app.detail_view() else {
        panic!("the plan opens as a document");
    };
    doc.focus
}

#[test]
fn open_plan_opens_a_tasks_plan_at_its_todo_and_says_when_there_is_none() {
    let (mut app, _dir) = app_with_plan_file(
        "---\nname: a\ntodos:\n- id: one\n  content: first\n- id: two\n  content: second\n---\n",
    );
    let mut handed = part("pa", "r", R);
    handed.plan = Some(path("a"));
    handed.plan_todo = Some("two".to_string());
    app.process_command(UiCommand::SetTasks(vec![
        handed,
        request("r", "lead", vec![item("x", Todo, None)]),
    ]));
    app.task_list.open_every_plan();
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "x", "@pa"]
    );

    open_plan(&mut app, 1);
    assert_eq!(notice(&app), Some("No plan to open"));
    open_plan(&mut app, 3);
    assert_eq!(open_plan_focus(&app), Some(1), "the plan opens at the todo");
}

#[test]
fn a_click_on_a_plan_header_opens_its_file_and_on_a_todo_at_the_todo() {
    let (mut app, _dir) =
        app_with_plan_file("---\nname: a\ntodos:\n- content: a 0\n- content: a 1\n---\n");
    app.process_command(UiCommand::SetPlans(vec![plan("a", &[Todo, Todo])]));
    app.task_list.open_every_plan();
    app.set_task_rows_area(Rect::new(10, 5, 30, 8), 0);
    assert_eq!(shape(app.task_list()), ["=Earlier", "-a", "#a 0", "#a 1"]);

    app.click_task_row(20, 6);
    assert_eq!(
        open_plan_focus(&app),
        None,
        "the header opens the plan at the top"
    );
    app.close_detail();
    // Rows 7 and 8 are the first todo's, 9 and 10 the second's.
    app.click_task_row(20, 9);
    assert_eq!(open_plan_focus(&app), Some(1), "a todo opens at the todo");
    app.close_detail();

    assert!(!app.open_row_menu(Pane::Side, 20, 5), "a day has no menu");
    assert!(app.open_row_menu(Pane::Side, 20, 6));
    let items = app.context_menu().map(|menu| menu.items.clone());
    assert_eq!(items, Some(vec![MenuItem::OpenPlan]), "a plan has no task");
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert!(app.open_row_menu(Pane::Side, 20, 10));
    let items = app.context_menu().map(|menu| menu.items.clone());
    assert_eq!(items, Some(vec![MenuItem::OpenPlan, MenuItem::GoToTask]));
    app.pick_menu_item(MenuItem::OpenPlan);
    assert_eq!(
        open_plan_focus(&app),
        Some(1),
        "the menu on a todo opens the plan too"
    );
}

#[test]
fn a_click_opens_a_plan_and_its_fold_glyph_folds_it() {
    let (mut app, _dir) = app_with_plan_file("a\n");
    app.process_command(UiCommand::SetPlans(vec![plan("a", &[Todo])]));
    app.set_task_rows_area(Rect::new(10, 5, 30, 8), 0);
    assert_eq!(shape(app.task_list()), ["=Earlier", "+a"]);

    app.click_task_row(11, 6);
    assert!(app.detail_view().is_none());
    assert_eq!(shape(app.task_list()), ["=Earlier", "-a", "#a 0"]);
    app.click_task_row(11, 6);
    assert_eq!(shape(app.task_list()), ["=Earlier", "+a"]);
    app.click_task_row(20, 6);
    assert!(matches!(app.detail_view(), Some(DetailView::Plan(_))));
}

#[test]
fn a_plan_leaves_the_open_side_tab_alone() {
    let mut app = App::new();
    app.show_side_tab(SidePanelTab::Files);
    app.process_command(UiCommand::SetPlan(Some(plan("a", &[Todo, Todo]))));
    assert_eq!(app.side_tab(), SidePanelTab::Files);

    app.process_command(UiCommand::SetPlan(Some(plan("a", &[Done, Todo]))));
    assert_eq!(app.side_tab(), SidePanelTab::Files);

    app.process_command(UiCommand::SetPlan(Some(plan("b", &[Todo]))));
    assert_eq!(app.side_tab(), SidePanelTab::Files);
}

#[test]
fn set_plan_marks_the_listed_plan() {
    let mut app = App::new();
    app.process_command(UiCommand::SetPlans(vec![
        plan("a", &[Todo]),
        plan("b", &[Done]),
    ]));
    app.process_command(UiCommand::SetPlan(Some(plan("b", &[Done, Todo]))));
    let list = app.task_list();
    assert!(list.is_current(&list.plans()[1]));
    assert_eq!(list.plans()[1].todos.len(), 2);
}

/// The states of the open plan document's todos.
fn open_plan_states(app: &App) -> Vec<TodoState> {
    let Some(DetailView::Plan(doc)) = app.detail_view() else {
        panic!("the plan opens as a document");
    };
    doc.todos.iter().map(|todo| todo.state).collect()
}

/// The bug: a plan opened as a document kept the todos it read when it
/// opened, unchecked, while the agent completed them.
#[test]
fn an_open_plan_follows_its_todos_as_the_agent_completes_them() {
    let (mut app, dir) =
        app_with_plan_file("---\nname: a\ntodos:\n- content: a 0\n- content: a 1\n---\n");
    app.open_plan_doc(&dir.path().join(".aura/plans/a.plan.md"), None);
    assert_eq!(open_plan_states(&app), [Todo, Todo]);

    app.process_command(UiCommand::SetPlan(Some(plan("a", &[Done, Doing]))));
    assert_eq!(open_plan_states(&app), [Done, Doing], "the plan row moved");

    app.process_command(UiCommand::UpsertPlan(plan("a", &[Done, Done])));
    assert_eq!(open_plan_states(&app), [Done, Done], "the TASKS copy moved");

    app.process_command(UiCommand::UpsertPlan(plan("b", &[Todo, Todo])));
    app.process_command(UiCommand::SetPlans(vec![plan("b", &[Todo, Todo])]));
    assert_eq!(
        open_plan_states(&app),
        [Done, Done],
        "another plan leaves it alone"
    );
}
