//! The channel's TASKS tab, its third, after QUEUE: every plan and task in
//! the channel's folder.

use super::channel_member_chat::{app_in_channel_with_events, switch_request};
use super::*;
use crate::events::{PlanView, TaskView, TodoState, TodoView};

fn plan(path: &str, todos: &[&str]) -> PlanView {
    PlanView {
        step: None,
        path: path.to_string(),
        name: path.trim_end_matches(".plan.md").to_string(),
        todos: todos
            .iter()
            .map(|content| TodoView {
                id: None,
                content: (*content).to_string(),
                state: TodoState::Pending,
                assignee: None,
                task: None,
                blocked_by: None,
                ready: false,
                proof: None,
            })
            .collect(),
        changed_ms: None,
        stage: None,
    }
}

fn task(id: &str, agent: &str) -> TaskView {
    TaskView {
        id: id.to_string(),
        title: id.to_string(),
        agent_id: agent.to_string(),
        ..TaskView::default()
    }
}

/// `#zode`, coordinated by `bb` and open on it at its TASKS tab, with a
/// plan of two todos and a task by each of `aa`, `bb` and `cc`, an agent
/// of no channel working in the same folder.
fn channel_with_tasks() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, mut rx) = app_with_agents();
    app.process_command(UiCommand::SetChannels(vec![zode("bb")]));
    app.open_channel_by_id("c1");
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    while rx.try_recv().is_ok() {}
    app.process_command(UiCommand::SetPlans(vec![plan(
        "auth.plan.md",
        &["Add the table", "Write the handler"],
    )]));
    app.process_command(UiCommand::SetTasks(vec![
        task("ta", "aa"),
        task("tb", "bb"),
        task("tc", "cc"),
    ]));
    app.show_side_tab(SidePanelTab::Tasks);
    assert_eq!(app.side_tab(), SidePanelTab::Tasks);
    (app, rx)
}

fn listed_tasks(app: &App) -> Vec<&str> {
    let list = app.task_list();
    list.scoped_tasks().map(|task| task.id.as_str()).collect()
}

fn plan_names(app: &App) -> Vec<&str> {
    let list = app.task_list();
    list.plans().iter().map(|plan| plan.name.as_str()).collect()
}

#[test]
fn test_the_channels_tasks_list_every_agents_work_in_its_folder() {
    let (mut app, _rx) = channel_with_tasks();
    assert_eq!(app.side_scope(), SideScope::Agent, "the user's scope");
    assert_eq!(listed_tasks(&app), ["ta", "tb", "tc"]);
    assert_eq!(app.task_list().hidden(), 0);
    assert_eq!(app.task_list().hidden_plans(), 0);

    // Back among the agents, TASKS lists the side panel's scope again.
    app.show_agents_tab(AgentsTab::Projects);
    assert!(!app.channel_open());
    assert_eq!(app.task_list().hidden(), 2);
}

#[test]
fn test_keys_leave_the_channels_tasks_to_the_pointer() {
    let (mut app, _rx) = channel_with_tasks();
    assert_eq!(
        app.task_list().rows().len(),
        5,
        "the day and four folded plan groups"
    );
    assert_eq!(app.task_list().selected(), 1, "the plan, past the day");

    for code in [
        KeyCode::Down,
        KeyCode::End,
        KeyCode::Char(' '),
        KeyCode::Right,
    ] {
        app.handle_key(key(code));
    }
    assert_eq!(app.task_list().selected(), 1, "no key moves the highlight");
    assert_eq!(app.task_list().rows().len(), 5, "nor opens the plan");
    assert_eq!(app.input(), " ", "the input took them");
    assert_eq!(app.side_tab(), SidePanelTab::Tasks);
}

#[test]
fn test_clicking_and_hovering_a_row_of_the_channels_tasks() {
    let (mut app, _rx) = channel_with_tasks();
    drawn_text(&mut app);
    let rows = app.areas.task_rows.expect("the tree is drawn");
    let todo = (rows.x + 8, rows.y + 2);
    let fold = rows.x + u16::try_from(crate::components::ROW_INSET).unwrap_or(0);

    // The plan starts folded; its fold glyph opens it.
    click_at(&mut app, (fold, rows.y + 1));
    assert_eq!(
        app.task_list().rows().len(),
        7,
        "the day, four plan groups and the open plan’s todos"
    );
    drawn_text(&mut app);

    app.handle_mouse(mouse(MouseEventKind::Moved, todo.0, todo.1));
    assert_eq!(app.hover(), Some(HoverTarget::TaskRow(2)));
    click_at(&mut app, todo);
    assert_eq!(app.task_list().selected(), 2);

    // The day's header above the plan lights, and a click folds the day
    // to its header and opens it again.
    app.handle_mouse(mouse(MouseEventKind::Moved, todo.0, rows.y));
    assert_eq!(app.hover(), Some(HoverTarget::TaskRow(0)));
    click_at(&mut app, (todo.0, rows.y));
    assert_eq!(app.task_list().rows().len(), 1, "only the day's header");
    click_at(&mut app, (todo.0, rows.y));
    assert_eq!(app.task_list().rows().len(), 7);

    // The plan's fold glyph folds it again.
    click_at(&mut app, (fold, rows.y + 1));
    assert_eq!(app.task_list().rows().len(), 5);
}

#[test]
fn test_clicking_a_plan_opens_it_over_the_channels_chat() {
    let (mut app, _rx) = channel_with_tasks();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("auth.plan.md"),
        "# Auth\n\n- [ ] Add the table\n- [ ] Write the handler\n",
    )
    .unwrap();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    drawn_text(&mut app);
    let rows = app.areas.task_rows.expect("the tree is drawn");
    click_at(&mut app, (rows.x + 8, rows.y + 1));
    assert!(
        matches!(app.detail_view(), Some(DetailView::Plan(_))),
        "{:?}",
        app.detail_view()
    );
}

#[test]
fn test_opening_a_members_task_opens_its_chat_in_the_channel() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    let spawned = |id: &str, agent: &str| TaskView {
        parent: Some("rq".to_string()),
        ..task(id, agent)
    };
    app.process_command(UiCommand::SetTasks(vec![
        task("rq", "co"),
        spawned("tr", "re"),
        spawned("tx", "xx"),
    ]));
    app.show_side_tab(SidePanelTab::Tasks);
    app.task_list.open_every_plan();
    open_task(&mut app, "tr");
    assert_eq!(switch_request(&mut rx).as_deref(), Some("re"));
    assert!(app.channel_open());
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    assert_eq!(app.selected_channel_member(), 1, "its MEMBERS row too");
    assert_eq!(app.side_tab(), SidePanelTab::Tasks, "TASKS stays open");

    // An agent of no channel is the agent app's to show.
    open_task(&mut app, "tx");
    assert_eq!(switch_request(&mut rx).as_deref(), Some("xx"));
}

/// Open the row of task `id`, as a click on it does.
fn open_task(app: &mut App, id: &str) {
    let rows = app.task_list().rows().len();
    let found = (0..rows).any(|row| {
        app.task_list.select(row);
        app.task_list()
            .selected_task()
            .is_some_and(|task| task.id == id)
    });
    assert!(found, "no row for {id}");
    app.open_selected_task_row();
}

#[test]
fn test_a_plan_another_agent_writes_or_moves_on_shows_at_once() {
    let (mut app, _rx) = channel_with_tasks();
    let upsert = |plan: PlanView| UiCommand::ForAgent {
        agent_id: "bb".to_string(),
        command: Box::new(UiCommand::UpsertPlan(plan)),
    };
    app.process_command(upsert(plan("parser.plan.md", &["Split the lexer"])));
    assert_eq!(plan_names(&app), ["parser", "auth"], "a new plan on top");

    let mut moved_on = plan("auth.plan.md", &["Add the table", "Write the handler"]);
    moved_on.todos[0].state = TodoState::Completed;
    app.process_command(upsert(moved_on));
    assert_eq!(plan_names(&app), ["parser", "auth"], "a known one stays");
    let list = app.task_list();
    assert_eq!(list.plans()[1].progress(), (1, 2));
    assert!(
        list.plans().iter().all(|plan| !list.is_current(plan)),
        "none is marked as the one being built"
    );

    // Only the agent on screen's folder is listed.
    app.process_command(UiCommand::ForAgent {
        agent_id: "aa".to_string(),
        command: Box::new(UiCommand::UpsertPlan(plan("other.plan.md", &[]))),
    });
    assert_eq!(plan_names(&app).len(), 2);
}
