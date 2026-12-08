use super::*;

#[test]
fn requests_have_no_row_their_items_and_parts_do_at_the_left_edge() {
    let mut list = list_of(
        Vec::new(),
        vec![
            part("p", "r", R),
            request(
                "r",
                "lead",
                vec![item("x", Done, None), item("y", Todo, None)],
            ),
        ],
    );
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        ["=Earlier", "-Request: asked r", "x", "y", "@p"]
    );
    assert!(
        list.rows().iter().all(|row| row.depth() == 0),
        "icons sit under the header's arrow"
    );
}

#[test]
fn a_request_with_nothing_else_to_list_has_its_own_row() {
    let mut list = list_of(
        Vec::new(),
        vec![TaskView {
            initial_plan: Some("\n  Check login\nThen logout".into()),
            ..request("r", "lead", Vec::new())
        }],
    );
    assert!(list.select_task("r"));
    assert_eq!(shape(&list), ["=Earlier", "-Plan: Check login", "@r"]);
}

#[test]
fn an_agents_list_is_merged_across_its_requests_newest_state_wins() {
    let mut list = list_of(
        Vec::new(),
        vec![
            request(
                "commit",
                "lead",
                vec![
                    item("a", Done, None),
                    item("b", Done, None),
                    item("c", Todo, None),
                ],
            ),
            request(
                "impl",
                "lead",
                vec![item("a", Done, None), item("b", Doing, None)],
            ),
        ],
    );
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        ["=Earlier", "-Request: asked impl", "a", "b", "c"]
    );
    let TaskRow::Item { task, item, .. } = list.rows()[3] else {
        panic!("an item row");
    };
    assert_eq!(list.item(task, item).map(|i| i.state), Some(Done));
}

#[test]
fn the_agent_last_at_work_comes_first() {
    let mut list = list_of(
        Vec::new(),
        vec![
            request("new", "b", vec![item("b's", Todo, None)]),
            request("old", "a", vec![item("a's", Todo, None)]),
        ],
    );
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        [
            "=Earlier",
            "-Request: asked new",
            "b's",
            "-Request: asked old",
            "a's"
        ]
    );
}

#[test]
fn a_task_sits_one_level_under_the_item_it_does_even_after_the_list_moves_on() {
    let tasks = vec![
        request(
            "later",
            "lead",
            vec![item("x", Todo, None), item("y", Todo, None)],
        ),
        part("p2", "first", R),
        part("p1", "first", R),
        request(
            "first",
            "lead",
            vec![item("x", Todo, Some("p1")), item("y", Todo, None)],
        ),
    ];
    let mut list = list_of(Vec::new(), tasks);
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        [
            "=Earlier",
            "-Request: asked first",
            "-x",
            "  @p1",
            "y",
            "@p2"
        ],
        "p1 does x, which the later list carries without the link"
    );
}

#[test]
fn a_tasks_own_parts_nest_under_it_and_its_items_are_not_listed() {
    let mut list = list_of(
        Vec::new(),
        vec![
            part("q", "p", R),
            part("p", "r", R),
            request("r", "lead", Vec::new()),
        ],
    );
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        ["=Earlier", "-Request: asked r", "-@p", "  @q"]
    );
}

#[test]
fn done_items_fold_their_tasks_and_folds_stick() {
    let tasks = || {
        vec![
            part("p1", "r", C),
            request("r", "lead", vec![item("x", Done, Some("p1"))]),
        ]
    };
    let mut app = app_on_tasks(Vec::new(), tasks());
    app.task_list.open_every_plan();
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "+x"]
    );

    toggle_row(&mut app, 2);
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "-x", "  @p1"]
    );
    app.process_command(UiCommand::SetTasks(tasks()));
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "-x", "  @p1"],
        "the fold survives updates"
    );
    assert_eq!(selected_shape(&app), "-x", "and so does the highlight");

    toggle_row(&mut app, 3);
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "-x", "  @p1"],
        "a task with nothing under it has nothing to fold"
    );
    toggle_row(&mut app, 2);
    assert_eq!(
        shape(app.task_list()),
        ["=Earlier", "-Request: asked r", "+x"]
    );
    assert_eq!(selected_shape(&app), "+x");
}

#[test]
fn a_new_request_keeps_the_highlight_on_its_item() {
    let mut app = app_on_tasks(
        Vec::new(),
        vec![request(
            "one",
            "lead",
            vec![item("x", Todo, None), item("y", Todo, None)],
        )],
    );
    app.task_list.open_every_plan();
    app.task_list.select(usize::MAX);
    assert_eq!(selected_shape(&app), "y");
    app.process_command(UiCommand::UpsertTask(request(
        "two",
        "other",
        vec![item("z", Todo, None)],
    )));
    assert_eq!(
        shape(app.task_list()),
        [
            "=Earlier",
            "+Request: asked two",
            "-Request: asked one",
            "x",
            "y"
        ]
    );
    assert_eq!(selected_shape(&app), "y");
}
