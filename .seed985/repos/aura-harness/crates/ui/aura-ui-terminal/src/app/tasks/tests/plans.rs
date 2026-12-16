use super::*;

/// Plan `auth` with todos `auth 0`, which `p1` does, and `auth 1`;
/// `build` builds it with items of its own and hands out `p1` and
/// then `p2`.
fn building() -> (PlanView, Vec<TaskView>) {
    let mut auth = plan("auth", &[Doing, Todo]);
    auth.todos[0].task = Some("p1".to_string());
    let build = TaskView {
        plan: Some(path("auth")),
        builds: true,
        ..request("build", "lead", vec![item("own 0", Todo, None)])
    };
    let tasks = vec![part("p2", "build", R), part("p1", "build", R), build];
    (auth, tasks)
}

#[test]
fn the_build_adds_no_items_and_its_tasks_go_under_the_todos_they_do() {
    let (auth, tasks) = building();
    let mut list = list_of(vec![auth], tasks);
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        ["=Earlier", "-auth", "#-auth 0", "  @p1", "#auth 1", "@p2"]
    );
    assert!(list.is_hidden_build("build"));
    assert!(!list.is_hidden_build("p1"), "only the request is hidden");
}

#[test]
fn a_build_whose_plan_is_not_listed_lists_its_items_under_no_plan() {
    let (_, tasks) = building();
    let mut list = list_of(vec![plan("other", &[Todo])], tasks);
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        [
            "=Earlier",
            "-other",
            "#other 0",
            "-Referenced plan: .aura/plans/auth.plan.md",
            "own 0",
            "@p1",
            "@p2"
        ]
    );
    assert!(!list.is_hidden_build("build"));
}

#[test]
fn every_plan_starts_folded_new_ones_too() {
    let mut list = list_of(
        vec![
            plan("todos", &[Todo]),
            plan("task", &[Done]),
            plan("done", &[Done]),
        ],
        vec![
            TaskView {
                plan: Some(path("task")),
                ..request("r", "lead", vec![item("x", Todo, None)])
            },
            request("loose", "lead", vec![item("y", Todo, None)]),
        ],
    );
    assert_eq!(
        shape(&list),
        [
            "=Earlier",
            "+todos",
            "+task",
            "+done",
            "+Request: asked loose"
        ],
        "todos left, an open task or none, or no plan: each group is a folded header"
    );

    list.set_current_plan(Some(&plan("b", &[Todo])));
    assert_eq!(
        shape(&list),
        [
            "=Earlier",
            "+b",
            "+todos",
            "+task",
            "+done",
            "+Request: asked loose"
        ],
        "the plan being worked on comes first, folded"
    );
    list.upsert_plan(plan("late", &[Doing]));
    assert!(
        shape(&list).contains(&"+late".to_string()),
        "a plan arriving later starts folded: {:?}",
        shape(&list)
    );
}

#[test]
fn a_plan_the_user_opens_or_folds_stays_so_across_updates() {
    let mut list = list_of(vec![plan("a", &[Todo]), plan("b", &[Todo])], Vec::new());
    assert_eq!(shape(&list), ["=Earlier", "+a", "+b"]);
    list.select(1);
    list.toggle_selected();
    assert_eq!(shape(&list), ["=Earlier", "-a", "#a 0", "+b"]);

    list.set_plans(vec![plan("a", &[Todo, Done]), plan("b", &[Todo])]);
    list.upsert(request("r", "lead", vec![item("x", Todo, None)]));
    assert_eq!(
        shape(&list),
        ["=Earlier", "-a", "#a 0", "#a 1", "+b", "+Request: asked r"],
        "the plan the user opened stays open"
    );

    list.select(1);
    list.toggle_selected();
    list.set_plans(vec![plan("a", &[Done, Done]), plan("b", &[Todo])]);
    assert_eq!(
        shape(&list),
        ["=Earlier", "+a", "+b", "+Request: asked r"],
        "the plan the user folded stays folded"
    );
}

#[test]
fn no_plan_starts_folded_and_keeps_the_users_fold() {
    let mut list = list_of(
        Vec::new(),
        vec![request("r", "lead", vec![item("x", Todo, None)])],
    );
    assert_eq!(
        shape(&list),
        ["=Earlier", "+Request: asked r"],
        "folded as it starts"
    );
    list.select(1);
    list.toggle_selected();
    assert_eq!(
        shape(&list),
        ["=Earlier", "-Request: asked r", "x"],
        "a click opens it"
    );

    list.upsert(request("s", "other", vec![item("y", Todo, None)]));
    assert_eq!(
        shape(&list),
        ["=Earlier", "+Request: asked s", "-Request: asked r", "x"],
        "the group the user opened stays open"
    );

    list.select(2);
    list.toggle_selected();
    list.upsert(request("t", "third", vec![item("z", Todo, None)]));
    assert_eq!(
        shape(&list),
        [
            "=Earlier",
            "+Request: asked t",
            "+Request: asked s",
            "+Request: asked r"
        ],
        "the group the user folded stays folded"
    );
}

#[test]
fn selecting_a_folded_task_opens_its_group_and_item() {
    let mut list = list_of(
        Vec::new(),
        vec![
            part("p1", "r", C),
            request("r", "lead", vec![item("x", Done, Some("p1"))]),
        ],
    );
    assert_eq!(
        shape(&list),
        ["=Earlier", "+Request: asked r"],
        "folded as it starts"
    );
    assert!(list.select_task("p1"));
    assert_eq!(
        shape(&list),
        ["=Earlier", "-Request: asked r", "-x", "  @p1"]
    );
    assert_eq!(list.selected(), 3);
    assert!(!list.select_task("missing"));
    assert!(
        !list.select_task("r"),
        "a request has no row; its group's header is highlighted"
    );
    assert_eq!(list.selected(), 1);
}

/// Pick Go to task from the menu of row `index`.
fn go_to_task(app: &mut App, index: usize) {
    let row = app.task_list().rows()[index];
    app.run_task_item(MenuItem::GoToTask, row);
}

#[test]
fn go_to_task_selects_the_task_doing_a_todo_or_item_or_says_why_not() {
    let (mut auth, mut tasks) = building();
    auth.todos[1].task = Some("build".to_string());
    tasks.push(part("p3", "r", R));
    tasks.push(request(
        "r",
        "other",
        vec![item("x", Todo, Some("p3")), item("y", Todo, None)],
    ));
    let mut app = app_on_tasks(vec![auth], tasks);
    app.task_list.open_every_plan();
    assert_eq!(
        shape(app.task_list()),
        [
            "=Earlier",
            "-auth",
            "#-auth 0",
            "  @p1",
            "#auth 1",
            "@p2",
            "-Request: asked r",
            "-x",
            "  @p3",
            "y"
        ]
    );

    go_to_task(&mut app, 1);
    assert_eq!(notice(&app), Some("Select a todo to jump to its task"));
    toggle_row(&mut app, 2);
    go_to_task(&mut app, 2);
    assert_eq!(selected_shape(&app), "  @p1", "the todo opens to show it");

    go_to_task(&mut app, 4);
    assert_eq!(notice(&app), Some("This todo is part of the plan's build"));
    assert_eq!(selected_shape(&app), "#auth 1", "the highlight stays put");

    go_to_task(&mut app, 9);
    assert_eq!(notice(&app), Some("No task is doing this todo"));
    go_to_task(&mut app, 7);
    assert_eq!(selected_shape(&app), "  @p3", "an item's task");
}

#[test]
fn clicks_show_the_agent_and_fold_on_the_icon() {
    let (tx, mut rx) = mpsc::channel(8);
    let mut app = App::new().with_event_sender(tx);
    app.process_command(UiCommand::SetTasks(vec![
        part("p", "r", R),
        request("r", "lead", vec![item("x", Todo, Some("p"))]),
    ]));
    app.show_side_tab(SidePanelTab::Tasks);
    app.set_task_rows_area(Rect::new(10, 5, 30, 8), 0);
    assert_eq!(shape(app.task_list()), ["=Earlier", "+Request: asked r"]);
    app.click_task_row(20, 6);
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "-x", "  @p"],
        "No Plan opens anywhere"
    );

    // Column 1 of the rows holds every icon at the left edge.
    app.click_task_row(11, 7);
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "+x"]
    );
    app.click_task_row(20, 7);
    assert_eq!(
        switched(&mut rx).as_deref(),
        Some("agent-p"),
        "an item shows the agent of the task doing it, not its request's"
    );
    app.click_task_row(20, 6);
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "+Request: asked r"],
        "No Plan folds anywhere"
    );
}
