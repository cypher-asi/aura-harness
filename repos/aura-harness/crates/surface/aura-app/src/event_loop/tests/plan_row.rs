//! A channel member's plan row moves with its work: the count of its
//! plan's finished steps and the software factory's stage, from 0/N while
//! it starts building to N/N while it ships, then gone once the plan is
//! complete. The bug: a cloud member's row sat at "0/7 · plan" the whole
//! time, as the hub dropped the todo lists its machine streamed, never
//! seeded the build's list, and never named the stage.

use super::inbox::channel_with_member;
use super::*;
use crate::cloud::RemoteEvent;
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::factory::flow::Stage;
use crate::event_loop::factory::hooks::{self, TurnState};
use crate::event_loop::turns::{Prompt, Work};
use aura_exec_tools::plan_tools::CREATE_PLAN_TOOL_NAME;
use aura_exec_tools::todo::{TodoItem, TodoStatus, TODO_WRITE_TOOL_NAME};
use aura_model::{ContentBlock, Message, Role, ToolResultContent};
use aura_ui_terminal::{render, App, Theme};

const PLAN: &str = ".aura/plans/bench_00000001.plan.md";
const NAME: &str = "Re-run the streaming benchmark";
const STEPS: [(&str, &str); 3] = [
    ("setup", "Set up the benchmark"),
    ("run", "Run it on the native chat"),
    ("report", "Report the numbers"),
];
const WELL: TurnState = TurnState {
    ok: true,
    interrupted: false,
};

/// A turn started with `prompt` that called `name` with `input`, which
/// answered `result`.
fn turn_calling(prompt: &str, name: &str, input: serde_json::Value, result: &str) -> Vec<Message> {
    vec![
        Message::user(prompt),
        Message {
            role: Role::Assistant,
            content: vec![ContentBlock::ToolUse {
                id: "1".to_string(),
                name: name.to_string(),
                input,
            }],
        },
        Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "1".to_string(),
                content: ToolResultContent::Text(result.to_string()),
                is_error: false,
            }],
        },
    ]
}

/// The planning turn: `create_plan` wrote the plan with its three steps.
fn planned(prompt: &str) -> Vec<Message> {
    let todos: Vec<serde_json::Value> = STEPS
        .iter()
        .map(|(id, content)| serde_json::json!({"id": id, "content": content}))
        .collect();
    let input = serde_json::json!({"name": NAME, "overview": "o", "plan": "p", "todos": todos});
    let saved = format!("Plan saved: {PLAN}\nCreated plan '{NAME}' with 3 todos:");
    turn_calling(prompt, CREATE_PLAN_TOOL_NAME, input, &saved)
}

/// The member's todo list with its first `done` steps completed and the
/// next one under way, with ids of its own, as a model may write them.
fn list(done: usize) -> Vec<TodoItem> {
    STEPS
        .iter()
        .enumerate()
        .map(|(at, (_, content))| TodoItem {
            id: format!("step-{at}"),
            content: (*content).to_string(),
            status: match at.cmp(&done) {
                std::cmp::Ordering::Less => TodoStatus::Completed,
                std::cmp::Ordering::Equal => TodoStatus::InProgress,
                std::cmp::Ordering::Greater => TodoStatus::Pending,
            },
            assignee: None,
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        })
        .collect()
}

/// A plan row as sent: its progress and stage.
type Shown = ((usize, usize), Option<String>);
/// A plan row as sent, or `None` for a row taken away.
type Row = Option<Shown>;

/// The plan rows `sent` shows, in order.
fn rows_sent(sent: &[UiCommand]) -> Vec<Row> {
    sent.iter()
        .filter_map(|command| match command {
            UiCommand::SetPlan(plan) => Some(
                plan.as_ref()
                    .map(|plan| (plan.progress(), plan.stage.clone())),
            ),
            _ => None,
        })
        .collect()
}

/// The commands sent to `agent` since last asked.
fn sent_to(commands: &mut mpsc::Receiver<UiCommand>, agent: AgentId) -> Vec<UiCommand> {
    let hex = agent.to_hex();
    drain(commands)
        .into_iter()
        .filter(|(to, _)| to.as_deref() == Some(hex.as_str()))
        .map(|(_, command)| command)
        .collect()
}

/// What the terminal's plan row reads once `app` took `command`: its
/// first row and the line under it; `None` when no row shows.
fn drawn(app: &mut App, command: UiCommand) -> Option<(String, String)> {
    app.process_command(command);
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| render(frame, app, &Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect();
    let at = rows.iter().position(|row| row.contains(NAME))?;
    Some((
        rows[at].clone(),
        rows.get(at + 1).cloned().unwrap_or_default(),
    ))
}

/// A row of the plan with `done` of its 3 steps done, at `stage`.
fn staged(done: usize, stage: &str) -> Shown {
    ((done, 3), Some(stage.to_string()))
}

/// The planning turn of `member`'s task: it writes the plan, and the
/// build it queues seeds the machine's todo list. Returns the build's
/// prompt and what the member's chat was sent.
async fn plan_the_task(
    state: &mut LoopState<'_>,
    commands: &mut mpsc::Receiver<UiCommand>,
    member: AgentId,
) -> (String, Vec<UiCommand>) {
    let task = "Re-run the native chat streaming benchmark";
    let typed = Prompt::typed(task.to_string(), Vec::new());
    hooks::plan_first_in_cloud(state, member, &typed).await;
    state.hub.factory_flows.note_prompt(member, task);
    let _ = sent_to(commands, member);
    assert!(hooks::after_cloud_turn(state, member, WELL, &planned(task)).await);
    let Some(Work::Prompt { prompt, .. }) = state.queued.pop_front(member) else {
        panic!("the build is not queued");
    };
    assert!(
        prompt.text.contains("- `setup`: Set up the benchmark"),
        "the build seeds the machine's todo list: {}",
        prompt.text
    );
    let sent = sent_to(commands, member);
    assert_eq!(rows_sent(&sent), [Some(staged(0, "Building"))]);
    (prompt.text, sent)
}

/// The build turn streams `member`'s todo list as it closes each step.
async fn stream_the_build(fixture: &Fixture, state: &LoopState<'_>, member: AgentId) {
    let (tx, mut rx) = mpsc::channel(8);
    for done in 1..=3 {
        tx.send(RemoteEvent::Todos(list(done))).await.unwrap();
    }
    drop(tx);
    let ui = AgentUi::new(fixture.commands_tx.clone(), member);
    let hub = Arc::clone(&state.hub);
    crate::event_loop::cloud::forward::forward_marking_waits(hub, member, &ui, &mut rx).await;
}

/// What the terminal (and the desktop, which draws it) shows for each
/// row `shown` sent, in order.
fn assert_drawn(shown: Vec<UiCommand>) {
    let mut app = App::new();
    let drawn: Vec<Option<(String, String)>> = shown
        .into_iter()
        .filter(|command| matches!(command, UiCommand::SetPlan(_)))
        .map(|command| drawn(&mut app, command))
        .collect();
    let expected = [
        ("0/3", "plan · building"),
        ("1/3", "plan · building"),
        ("2/3", "plan · building"),
        ("3/3", "plan · building"),
        ("3/3", "plan · shipping"),
    ];
    for (row, (count, detail)) in drawn.iter().zip(expected) {
        let (first, second) = row.as_ref().expect("a plan row");
        assert!(first.contains(count), "{count}: {first}");
        assert!(second.contains(detail), "{detail}: {second}");
    }
    assert_eq!(drawn.len(), expected.len() + 1);
    assert_eq!(drawn.last(), Some(&None), "then no row");
}

#[tokio::test]
async fn a_cloud_members_plan_row_counts_its_steps_through_build_and_ship() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let (build, mut shown) = plan_the_task(&mut state, &mut commands, member).await;

    state.hub.factory_flows.note_prompt(member, &build);
    stream_the_build(&fixture, &state, member).await;
    let sent = sent_to(&mut commands, member);
    let building = |done| Some(staged(done, "Building"));
    assert_eq!(rows_sent(&sent), [building(1), building(2), building(3)]);
    assert!(
        sent.iter()
            .any(|c| matches!(c, UiCommand::SetTodos(todos) if todos.len() == 3)),
        "its to-do drawer follows too"
    );
    shown.extend(sent);

    // The build ends unshipped: the factory asks it to ship.
    let list_input = serde_json::json!({ "todos": list(3) });
    let built = turn_calling(&build, TODO_WRITE_TOOL_NAME, list_input, "ok");
    assert!(hooks::after_cloud_turn(&mut state, member, WELL, &built).await);
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Shipping));
    let sent = sent_to(&mut commands, member);
    assert_eq!(rows_sent(&sent), [Some(staged(3, "Shipping"))]);
    shown.extend(sent);

    // It ships: the flow ends with the plan complete.
    let pushed = r#"{"merge_queue":{"branch":"aura/bench","head":"abc"}}"#;
    let ship = turn_calling("Ship it", "git_ship", serde_json::json!({}), pushed);
    state.hub.factory_flows.note_prompt(member, "Ship it");
    hooks::after_cloud_turn(&mut state, member, WELL, &ship).await;
    assert_eq!(state.hub.factory_flows.stage(member), None);
    let sent = sent_to(&mut commands, member);
    assert_eq!(rows_sent(&sent), [None], "a complete plan leaves the row");
    assert!(sent.iter().any(|c| matches!(
        c,
        UiCommand::ShowMessage(m) if m.content == format!("Plan complete: {NAME}")
    )));
    shown.extend(sent);
    let kept = state.hub.factory_flows.progress.get(member).unwrap();
    assert_eq!(kept.plan.progress(), (3, 3), "channel_tasks reads 3/3");
    assert_drawn(shown);
}

/// The events of a cloud turn that writes the plan of `task` and goes
/// straight on to build it: it edits a file, then closes two steps.
fn written_then_built(task: &str) -> Vec<RemoteEvent> {
    let turn = planned(task);
    let [ContentBlock::ToolUse { input, .. }] = &turn[1].content[..] else {
        unreachable!("one call");
    };
    let saved = format!("Plan saved: {PLAN}\nCreated plan '{NAME}' with 3 todos:");
    let start = |id: &str, name: &str| RemoteEvent::ToolStart {
        id: id.to_string(),
        name: name.to_string(),
    };
    let ended = |id: &str, result: &str| RemoteEvent::ToolResult {
        id: id.to_string(),
        result: result.to_string(),
        is_error: false,
    };
    vec![
        start("p", CREATE_PLAN_TOOL_NAME),
        RemoteEvent::ToolInput {
            id: "p".to_string(),
            input: input.to_string(),
        },
        ended("p", &saved),
        start("w", "write_file"),
        ended("w", "ok"),
        RemoteEvent::Todos(list(1)),
        RemoteEvent::Todos(list(2)),
    ]
}

/// Stream `events` as a cloud turn of `member`.
async fn stream(
    fixture: &Fixture,
    state: &LoopState<'_>,
    member: AgentId,
    events: Vec<RemoteEvent>,
) {
    let (tx, mut rx) = mpsc::channel(events.len().max(1));
    for event in events {
        tx.send(event).await.unwrap();
    }
    drop(tx);
    let ui = AgentUi::new(fixture.commands_tx.clone(), member);
    let hub = Arc::clone(&state.hub);
    crate::event_loop::cloud::forward::forward_marking_waits(hub, member, &ui, &mut rx).await;
}

/// The bug: a member that wrote its plan and went straight on to build it
/// in the same turn never had the plan's progress started (only a
/// planning turn's end started it), so its row kept the machine's file at
/// 0/N, or followed the plan of its last task, the whole build.
#[tokio::test]
async fn a_plan_written_and_built_in_one_turn_moves_its_row_as_it_goes() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    let old = aura_exec_tools::plan_tools::PlanMeta {
        name: "Old task".to_string(),
        ..Default::default()
    };
    let old = aura_exec_tools::plan_tools::PlanFile {
        meta: old,
        body: String::new(),
    };
    let progress = &state.hub.factory_flows.progress;
    progress.start(member, ".aura/plans/old.plan.md", old);
    let task = "Re-run the native chat streaming benchmark";
    let typed = Prompt::typed(task.to_string(), Vec::new());
    hooks::plan_first_in_cloud(&state, member, &typed).await;
    state.hub.factory_flows.note_prompt(member, task);
    let _ = sent_to(&mut commands, member);

    stream(&fixture, &state, member, written_then_built(task)).await;
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Building));
    let sent = sent_to(&mut commands, member);
    let names: Vec<&str> = (sent.iter())
        .filter_map(|command| match command {
            UiCommand::SetPlan(Some(plan)) => Some(plan.name.as_str()),
            _ => None,
        })
        .collect();
    assert!(names.iter().all(|name| *name == NAME), "{names:?}");
    let rows = [
        staged(0, "Planning"),
        staged(1, "Building"),
        staged(2, "Building"),
    ];
    assert_eq!(rows_sent(&sent), rows.map(Some));
}

/// The plans `sent` shows in a TASKS tab, as `(closed, total)`.
fn plans_upserted(sent: &[UiCommand]) -> Vec<(usize, usize)> {
    sent.iter()
        .filter_map(|command| match command {
            UiCommand::UpsertPlan(plan) if plan.path == PLAN => Some(plan.progress()),
            _ => None,
        })
        .collect()
}

/// The bug: the channel's TASKS tab kept a cloud member's plan at 0/3 the
/// whole build, as only the member's own plan row heard of its steps.
#[tokio::test]
async fn the_channels_tasks_tab_follows_a_cloud_members_plan_as_it_builds() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let coordinator = channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let (build, _) = plan_the_task(&mut state, &mut commands, member).await;

    // The coordinator is on screen, its TASKS tab on the member's folder.
    let folder = crate::event_loop::subagents::lock(&state.hub.registry)
        .project_folder(member)
        .expect("the member's project folder");
    state.hub.record_panel.set(coordinator);
    state.hub.factory.tasks.send_all(coordinator, &folder).await;
    let _ = sent_to(&mut commands, coordinator);

    state.hub.factory_flows.note_prompt(member, &build);
    stream_the_build(&fixture, &state, member).await;
    let sent = sent_to(&mut commands, coordinator);
    assert_eq!(plans_upserted(&sent), [(1, 3), (2, 3), (3, 3)]);

    let list_input = serde_json::json!({ "todos": list(3) });
    let built = turn_calling(&build, TODO_WRITE_TOOL_NAME, list_input, "ok");
    assert!(hooks::after_cloud_turn(&mut state, member, WELL, &built).await);
    let sent = sent_to(&mut commands, coordinator);
    assert_eq!(plans_upserted(&sent), [(3, 3)], "as it ships");
}
