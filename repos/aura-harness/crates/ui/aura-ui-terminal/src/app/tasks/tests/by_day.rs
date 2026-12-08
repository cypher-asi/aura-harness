use super::*;
use chrono::{Local, TimeZone};

/// Noon of March `day` 2026, local time, in ms since the epoch.
fn on(day: u32) -> u64 {
    let noon = Local
        .with_ymd_and_hms(2026, 3, day, 12, 0, 0)
        .single()
        .unwrap();
    u64::try_from(noon.timestamp_millis()).unwrap()
}

/// `task`, last moved on at `ms`.
fn at(ms: u64, task: TaskView) -> TaskView {
    TaskView {
        updated_ms: ms,
        ..task
    }
}

/// `plan`, its file last changed at `ms`.
fn changed(ms: u64, plan: PlanView) -> PlanView {
    PlanView {
        changed_ms: Some(ms),
        stage: None,
        ..plan
    }
}

#[test]
fn groups_go_under_the_day_they_last_moved_on_newest_first() {
    let on_b = TaskView {
        plan: Some(path("b")),
        state: C,
        ..request("rb", "lead", Vec::new())
    };
    let list = list_of(
        vec![
            changed(on(2), plan("a", &[Done])),
            changed(on(1), plan("b", &[Done])),
            plan("c", &[Done]),
        ],
        vec![
            at(on(4), on_b),
            at(on(3), request("r", "lead", vec![item("x", Done, None)])),
        ],
    );
    assert_eq!(
        shape(&list),
        [
            "=2026-03-04",
            "+b",
            "=2026-03-03",
            "+Request: asked r",
            "=2026-03-02",
            "+a",
            "=Earlier",
            "+c"
        ],
        "b's file is older than a's, but a task moved it on since"
    );
}

#[test]
fn within_a_day_the_plan_being_worked_on_comes_first_then_the_last_moved() {
    let hour = 3_600_000;
    let mut list = list_of(
        vec![
            changed(on(4) - hour, plan("early", &[Done])),
            changed(on(4) + hour, plan("late", &[Done])),
            changed(on(4) - hour, plan("built", &[Done])),
        ],
        vec![at(on(4), request("r", "lead", vec![item("x", Done, None)]))],
    );
    list.set_current_plan(Some(&changed(on(4) - hour, plan("built", &[Done]))));
    assert_eq!(
        shape(&list),
        [
            "=2026-03-04",
            "+built",
            "+late",
            "+early",
            "+Request: asked r"
        ]
    );
}

#[test]
fn an_agents_list_carried_over_goes_under_its_newest_day_and_folds_by_day() {
    let lead = |id: &str, items: &[&str]| {
        let items = items.iter().map(|content| item(content, Done, None));
        request(id, "lead", items.collect())
    };
    let mut list = list_of(
        Vec::new(),
        vec![
            at(on(4), lead("r2", &["y", "z"])),
            at(on(2), request("o1", "other", vec![item("x", Done, None)])),
            at(on(2), lead("r1", &["x", "y"])),
            at(on(1), lead("r0", &["w"])),
        ],
    );
    list.open_every_plan();
    assert_eq!(
        shape(&list),
        [
            "=2026-03-04",
            "-Request: asked r1",
            "x",
            "y",
            "z",
            "=2026-03-02",
            "-Request: asked o1",
            "x",
            "=2026-03-01",
            "-Request: asked r0",
            "w"
        ],
        "r1's list goes on in r2, so both are listed on r2's day; other's x is its own"
    );

    list.select(6);
    list.toggle_selected();
    list.set_tasks(list.tasks().to_vec());
    assert_eq!(
        shape(&list),
        [
            "=2026-03-04",
            "-Request: asked r1",
            "x",
            "y",
            "z",
            "=2026-03-02",
            "+Request: asked o1",
            "=2026-03-01",
            "-Request: asked r0",
            "w"
        ],
        "each day's No Plan folds on its own, and stays folded"
    );
}

/// An app on TASKS with work of no plan on March 4 and on March 2.
fn two_days() -> App {
    let mut app = app_on_tasks(
        Vec::new(),
        vec![
            at(on(4), request("new", "lead", vec![item("n", Todo, None)])),
            at(on(2), request("old", "lead", vec![item("o", Todo, None)])),
        ],
    );
    app.task_list.open_every_plan();
    app
}

#[test]
fn a_day_picked_lights_the_row_under_it() {
    let mut app = two_days();
    assert_eq!(
        shape(app.task_list()),
        [
            "=2026-03-04",
            "-Request: asked new",
            "n",
            "=2026-03-02",
            "-Request: asked old",
            "o"
        ]
    );
    assert_eq!(app.task_list().selected(), 1, "the first header under it");
    app.task_list.select(3);
    assert_eq!(app.task_list().selected(), 4);
    app.task_list.select(usize::MAX);
    assert_eq!(app.task_list().selected(), 5, "the last row");
    app.task_list.select(0);
    assert_eq!(app.task_list().selected(), 1);
}

#[test]
fn a_days_header_scrolls_in_with_the_first_row_under_it() {
    let mut app = two_days();
    // Four screen rows: an item takes two, a heading one.
    app.task_list.select(5);
    assert_eq!(
        app.sync_tasks_scroll(4),
        3,
        "the last rows that fit whole: the day, its No Plan and its item"
    );
    app.task_list.select(4);
    assert_eq!(
        app.sync_tasks_scroll(4),
        3,
        "the day comes in with its No Plan"
    );
    app.task_list.select(2);
    assert_eq!(app.sync_tasks_scroll(4), 2);
    app.task_list.select(1);
    assert_eq!(app.sync_tasks_scroll(4), 0, "so does the first day");
}

#[test]
fn selecting_a_task_opens_the_no_plan_group_of_its_day() {
    let mut list = list_of(
        Vec::new(),
        vec![
            at(on(4), request("new", "lead", vec![item("n", Todo, None)])),
            at(on(2), part("p", "old", C)),
            at(
                on(2),
                request("old", "lead", vec![item("o", Done, Some("p"))]),
            ),
        ],
    );
    list.open_every_plan();
    list.select(4);
    list.toggle_selected();
    assert_eq!(
        shape(&list),
        [
            "=2026-03-04",
            "-Request: asked new",
            "n",
            "=2026-03-02",
            "+Request: asked old"
        ]
    );

    assert!(list.select_task("p"));
    assert_eq!(
        shape(&list),
        [
            "=2026-03-04",
            "-Request: asked new",
            "n",
            "=2026-03-02",
            "-Request: asked old",
            "-o",
            "  @p"
        ]
    );
    assert_eq!(list.selected(), 6);

    list.select(4);
    list.toggle_selected();
    assert!(!list.select_task("old"), "a request has no row");
    assert_eq!(list.selected(), 4, "its day's No Plan header is lit");
    assert_eq!(shape(&list)[4], "-Request: asked old", "and opened");
}

#[test]
fn a_day_folds_to_its_header_and_selecting_its_work_opens_it() {
    let mut app = two_days();
    app.task_list.toggle_day(0);
    assert_eq!(
        shape(app.task_list()),
        ["=2026-03-04", "=2026-03-02", "-Request: asked old", "o"],
        "the newer day folded, the older open"
    );
    assert_eq!(app.task_list().selected(), 2, "never on a header");
    app.task_list.toggle_day(1);
    assert_eq!(shape(app.task_list()), ["=2026-03-04", "=2026-03-02"]);
    app.task_list.toggle_day(0);
    assert_eq!(
        shape(app.task_list())[..3],
        ["=2026-03-04", "-Request: asked new", "n"]
    );
    assert!(!app.task_list.select_task("old"), "a request has no row");
    assert_eq!(
        shape(app.task_list())[3..],
        ["=2026-03-02", "-Request: asked old", "o"],
        "its folded day opens to its group"
    );
}
