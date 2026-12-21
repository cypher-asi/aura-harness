//! A cloud member's work shows in the channel's TASKS tab under the plan
//! it writes and builds, as a local member's does. The bug: the hub put
//! no turn of a cloud member on the task board, so its plan stood alone
//! with nothing under it.

use super::inbox::channel_with_member;
use super::*;
use crate::cloud::RemoteEvent;
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::cloud::board;
use crate::event_loop::factory::hooks::{self, TurnState};
use crate::event_loop::tasks::load_all;
use crate::event_loop::turns::{Prompt, Request, Work};
use aura_exec_tools::plan_tools::CREATE_PLAN_TOOL_NAME;
use aura_exec_tools::todo::{TodoItem, TodoStatus, TODO_WRITE_TOOL_NAME};
use aura_model::{ContentBlock, Message, Role, ToolResultContent};
use aura_ui::events::{TaskState, TaskView, TodoState};

const PLAN: &str = ".aura/plans/bench_00000001.plan.md";
const STEPS: [(&str, &str); 2] = [("setup", "Set up the benchmark"), ("run", "Run it")];
const WELL: TurnState = TurnState {
    ok: true,
    interrupted: false,
};

/// A turn started with `prompt` that called `name` with `input`, which
/// answered `result`.
fn turn_calling(prompt: &str, name: &str, input: serde_json::Value, result: &str) -> Vec<Message> {
    let call = ContentBlock::ToolUse {
        id: "1".to_string(),
        name: name.to_string(),
        input,
    };
    let answer = ContentBlock::ToolResult {
        tool_use_id: "1".to_string(),
        content: ToolResultContent::Text(result.to_string()),
        is_error: false,
    };
    vec![
        Message::user(prompt),
        Message {
            role: Role::Assistant,
            content: vec![call],
        },
        Message {
            role: Role::User,
            content: vec![answer],
        },
    ]
}

/// The member's todo list with its first `done` steps completed.
fn list(done: usize) -> Vec<TodoItem> {
    STEPS
        .iter()
        .enumerate()
        .map(|(at, (id, content))| TodoItem {
            id: (*id).to_string(),
            content: (*content).to_string(),
            status: if at < done {
                TodoStatus::Completed
            } else {
                TodoStatus::Pending
            },
            assignee: None,
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        })
        .collect()
}

/// Stream a turn of `member` that calls `tool`, then sends each of
/// `lists`, as its machine does.
async fn stream(
    fixture: &Fixture,
    state: &LoopState<'_>,
    member: AgentId,
    tool: &str,
    lists: Vec<Vec<TodoItem>>,
) {
    let (tx, mut rx) = mpsc::channel(8);
    let start = RemoteEvent::ToolStart {
        id: "1".to_string(),
        name: tool.to_string(),
    };
    tx.send(start).await.unwrap();
    for items in lists {
        tx.send(RemoteEvent::Todos(items)).await.unwrap();
    }
    drop(tx);
    let ui = AgentUi::new(fixture.commands_tx.clone(), member);
    let hub = Arc::clone(&state.hub);
    crate::event_loop::cloud::forward::forward_marking_waits(hub, member, &ui, &mut rx).await;
}

/// The tasks `sent` shows `agent`'s TASKS tab, by id, newest last.
fn tasks_shown(sent: &[(Option<String>, UiCommand)], agent: AgentId) -> Vec<TaskView> {
    let hex = agent.to_hex();
    sent.iter()
        .filter_map(|(to, command)| match command {
            UiCommand::UpsertTask(view) if to.as_deref() == Some(hex.as_str()) => {
                Some(view.clone())
            }
            _ => None,
        })
        .collect()
}

/// The planning turn of `member`: it asks for `asked`, calls
/// `create_plan` and ends well. Returns its conversation.
async fn planning_turn(fixture: &Fixture, state: &LoopState<'_>, member: AgentId) -> Vec<Message> {
    let asked = "Re-run the streaming benchmark";
    let typed = Prompt::typed(asked.to_string(), Vec::new());
    hooks::plan_first_in_cloud(state, member, &typed).await;
    state.hub.factory_flows.note_prompt(member, asked);
    board::begin(&state.hub, member, &typed).await;
    stream(fixture, state, member, CREATE_PLAN_TOOL_NAME, Vec::new()).await;
    let todos: Vec<serde_json::Value> = STEPS
        .iter()
        .map(|(id, content)| serde_json::json!({"id": id, "content": content}))
        .collect();
    let input = serde_json::json!({"name": "Bench", "overview": "o", "plan": "p", "todos": todos});
    let saved = format!("Plan saved: {PLAN}\nCreated plan 'Bench' with 2 todos:");
    let planned = turn_calling(asked, CREATE_PLAN_TOOL_NAME, input, &saved);
    board::end_well(&state.hub, member, planned.clone(), "Planned.").await;
    planned
}

/// The build turn the factory queued for `member`: it streams its list
/// as it closes both steps and ends well.
async fn build_turn(fixture: &Fixture, state: &mut LoopState<'_>, member: AgentId) {
    let Some(Work::Prompt { prompt, .. }) = state.queued.pop_front(member) else {
        panic!("the build is not queued");
    };
    assert_eq!(prompt.request, Request::Build);
    state.hub.factory_flows.note_prompt(member, &prompt.text);
    board::begin(&state.hub, member, &prompt).await;
    let lists = vec![list(1), list(2)];
    stream(fixture, state, member, TODO_WRITE_TOOL_NAME, lists).await;
    let input = serde_json::json!({ "todos": list(2) });
    let built = turn_calling(&prompt.text, TODO_WRITE_TOOL_NAME, input, "ok");
    board::end_well(&state.hub, member, built, "Built.").await;
}

#[tokio::test]
async fn a_cloud_members_turns_are_tasks_under_the_plan_it_writes_and_builds() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let coordinator = channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    // The coordinator is on screen, its TASKS tab on the member's folder.
    let folder = crate::event_loop::subagents::lock(&state.hub.registry)
        .project_folder(member)
        .expect("the member's project folder");
    state.hub.record_panel.set(coordinator);
    state.hub.factory.tasks.send_all(coordinator, &folder).await;
    let _ = drain(&mut commands);

    let planned = planning_turn(&fixture, &state, member).await;
    let kept = load_all(&folder);
    assert_eq!(kept.len(), 1, "the planning turn is a task");
    let planning = &kept[0].view;
    assert_eq!(
        planning.plan.as_deref(),
        Some(PLAN),
        "under the plan it wrote"
    );
    assert!(!planning.builds);
    assert_eq!(planning.agent_id, member.to_hex());

    // The factory queues the build, which is the plan's own task.
    assert!(hooks::after_cloud_turn(&mut state, member, WELL, &planned).await);
    build_turn(&fixture, &mut state, member).await;
    let kept = load_all(&folder);
    assert_eq!(kept.len(), 2);
    let build = &kept[0].view;
    assert_eq!(build.plan.as_deref(), Some(PLAN));
    assert!(build.builds, "the plan's header, not a task of its own");
    let items: Vec<TodoState> = build.items.iter().map(|item| item.state).collect();
    assert_eq!(items, [TodoState::Completed, TodoState::Completed]);
    assert_eq!(build.state, TaskState::Completed);

    let shown = tasks_shown(&drain(&mut commands), coordinator);
    let planning_shown =
        |task: &TaskView| task.id == planning.id && task.plan.as_deref() == Some(PLAN);
    assert!(
        shown.iter().any(planning_shown),
        "the channel's TASKS tab hears of the planning task under its plan"
    );
    let build_shown = |task: &TaskView| task.id == build.id && task.state == TaskState::Completed;
    let shown_build = shown
        .into_iter()
        .find(build_shown)
        .expect("completed build upsert");
    assert_build_display(shown_build);
}

fn assert_build_display(shown_build: TaskView) {
    let bench = aura_ui::events::PlanView {
        path: PLAN.to_owned(),
        name: "Bench".to_owned(),
        ..Default::default()
    };
    let mut panel = aura_ui_terminal::App::new();
    panel.process_command(UiCommand::SetPlans(vec![bench]));
    panel.process_command(UiCommand::UpsertTask(shown_build.clone()));
    let list = panel.task_list();
    assert!(list.rows().iter().any(|row| row
        .plan()
        .and_then(|i| list.plans().get(i))
        .is_some_and(|p| Some(&p.path) == shown_build.plan.as_ref() && p.name == "Bench")));
    helpers::assert_completion_age(shown_build);
}

/// A turn that only answers is no task; its first tool call makes it one.
#[tokio::test]
async fn a_cloud_turn_is_a_task_from_its_first_tool_call() {
    let (fixture, _commands) = fixture();
    let member = fixture.second;
    channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    let folder = crate::event_loop::subagents::lock(&state.hub.registry)
        .project_folder(member)
        .expect("the member's project folder");
    let typed = Prompt::typed("Look into it".to_string(), Vec::new());
    board::begin(&state.hub, member, &typed).await;
    assert!(load_all(&folder).is_empty(), "nothing done yet");
    stream(&fixture, &state, member, "read_file", Vec::new()).await;
    assert_eq!(load_all(&folder).len(), 1);
}

#[tokio::test]
async fn a_missed_helper_report_reaches_the_cloud_plan_and_persisted_task() {
    use aura_exec_tools::todo::task_report_line;
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let planned = planning_turn(&fixture, &state, member).await;
    assert!(hooks::after_cloud_turn(&mut state, member, WELL, &planned).await);
    let Some(Work::Prompt { prompt, .. }) = state.queued.pop_front(member) else {
        panic!("the build is not queued");
    };
    let flows = &state.hub.factory_flows;
    flows.note_prompt(member, &prompt.text);
    board::begin(&state.hub, member, &prompt).await;
    let mut items = list(0);
    items[1].status = TodoStatus::InProgress;
    stream(
        &fixture,
        &state,
        member,
        TODO_WRITE_TOOL_NAME,
        vec![items.clone()],
    )
    .await;
    assert_eq!(flows.progress.get(member).unwrap().plan.progress(), (0, 2));
    let _ = drain(&mut commands);
    let mut messages = turn_calling(
        &prompt.text,
        TODO_WRITE_TOOL_NAME,
        serde_json::json!({"todos":items}),
        "ok",
    );
    messages.push(Message::user(task_report_line("run", true, None)));
    board::end_well(&state.hub, member, messages, "Reported.").await;
    assert_eq!(flows.progress.get(member).unwrap().plan.progress(), (1, 2));
    let folder = crate::event_loop::subagents::lock(&state.hub.registry)
        .project_folder(member)
        .unwrap();
    let tasks = load_all(&folder);
    let build = tasks.iter().find(|t| t.view.builds).unwrap();
    let marks: Vec<_> = build.view.items.iter().map(|item| item.state).collect();
    assert_eq!(marks, [TodoState::Pending, TodoState::Completed]);
}
