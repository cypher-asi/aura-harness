//! The keep-going sweep: a coordinator left free while open todos have
//! nobody on them is asked to start them, whatever its members are doing;
//! twice at most while nothing changes, then its channel is told.

use super::inbox::{assign_footer, channel_with_member, code};
use super::*;
use crate::event_loop::keep_going::sweep;
use crate::session_checkpoint::{now_ms, SessionCheckpoint, SessionUsage};
use aura_exec_tools::todo::{TodoItem, TodoStatus};

const ASKED: &str = "Nobody is on these open todos";

fn item(id: &str, content: &str) -> TodoItem {
    TodoItem {
        id: id.to_string(),
        content: content.to_string(),
        status: TodoStatus::Pending,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }
}

/// Leave `coordinator` idle with `todos`.
fn idle_with(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    coordinator: AgentId,
    todos: Vec<TodoItem>,
) {
    let registered = lock_registry_agent(fixture, coordinator);
    let mut session = fixture
        .hub
        .factory
        .open(&registered, Vec::new(), None)
        .unwrap();
    session.todos = todos;
    state.idle.insert(coordinator, session);
}

async fn sweeps(state: &mut LoopState<'_>, count: usize) {
    for _ in 0..count {
        sweep(state).await;
    }
}

/// Finish the turn an ask started; what `coordinator` was asked, from the
/// ask on.
async fn finish_ask(
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    coordinator: AgentId,
) -> String {
    let finished = next_done(done).await;
    handle_work_done(state, finished).await;
    let text = user_texts(state, coordinator)
        .into_iter()
        .rev()
        .find(|text| text.contains(ASKED))
        .expect("the ask");
    text[text.find(ASKED).unwrap()..].to_string()
}

/// The texts of the posts in `coordinator`'s channel.
fn posts(fixture: &Fixture, coordinator: AgentId) -> Vec<String> {
    let store = fixture.hub.channels.as_ref().unwrap();
    let channel = store.channel_of(&coordinator).unwrap().unwrap();
    store
        .posts(&channel, None)
        .unwrap()
        .into_iter()
        .map(|post| post.text)
        .collect()
}

#[tokio::test]
async fn a_free_coordinator_is_asked_to_start_todos_nobody_is_on_while_a_member_works() {
    let (fixture, mut commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let todos = vec![
        item("3", "Build the Render integration"),
        item("6", "Build the wgpu chat panel"),
    ];
    idle_with(&fixture, &mut state, coordinator, todos);
    // The member has todo 3, and owes its report.
    assign_footer(&fixture, coordinator, &code(&fixture, member)).await;
    let _assignment = notices.try_recv().unwrap();
    assert_eq!(
        channels::members_on_todos(&state.hub, coordinator),
        HashMap::from([("3".to_string(), code(&fixture, member))])
    );

    sweeps(&mut state, 2).await;
    assert!(!state.hub.is_running(coordinator), "not yet");
    sweep(&mut state).await;
    assert!(
        state.hub.is_running(coordinator),
        "asked on the third sweep"
    );
    let asked = finish_ask(&mut state, &mut done, coordinator).await;
    let list = &asked[..asked.find("\nStart each one").unwrap()];
    assert!(
        list.contains("- [ ] 6: Build the wgpu chat panel\n"),
        "{asked}"
    );
    assert!(!list.contains("Render"), "the member is on it: {asked}");
    let commands = drain(&mut commands);
    let shown = system_texts(&commands);
    assert!(
        !shown.contains("so the coordinator was asked to start it."),
        "shown once, as the turn's prompt: {shown}"
    );
    let prompted = commands.iter().any(|(_, command)| {
        matches!(command, UiCommand::TurnStarted { prompt: Some(prompt) }
            if prompt.text.contains("Nobody is on these open todos"))
    });
    assert!(prompted, "the chat shows the ask as its turn's prompt");
}

#[tokio::test]
async fn todos_someone_is_on_or_that_wait_draw_no_ask_until_they_can_start() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let restart = TodoItem {
        needs_user: Some("rebuild and restart the hub".to_string()),
        ..item("hub", "Restart the local hub")
    };
    let uploads = TodoItem {
        after: Some("3".to_string()),
        ..item("uploads", "Wire uploads into the panel")
    };
    let todos = vec![item("3", "Build the Render integration"), restart, uploads];
    idle_with(&fixture, &mut state, coordinator, todos);
    assign_footer(&fixture, coordinator, &code(&fixture, member)).await;
    let _assignment = notices.try_recv().unwrap();

    sweeps(&mut state, 6).await;
    assert!(
        !state.hub.is_running(coordinator),
        "each todo has a member on it or waits"
    );

    // Todo 3 is done, so the uploads can start.
    state.idle.get_mut(&coordinator).unwrap().todos[0].status = TodoStatus::Completed;
    sweeps(&mut state, 3).await;
    assert!(state.hub.is_running(coordinator));
    let asked = finish_ask(&mut state, &mut done, coordinator).await;
    let list = &asked[..asked.find("\nStart each one").unwrap()];
    assert!(
        list.contains("- [ ] uploads: Wire uploads into the panel\n"),
        "{asked}"
    );
    assert!(!list.contains("Restart the local hub"), "{asked}");
}

#[tokio::test]
async fn a_coordinator_the_user_stopped_or_with_work_waiting_is_not_asked() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    idle_with(
        &fixture,
        &mut state,
        coordinator,
        vec![item("6", "Build the wgpu chat panel")],
    );

    state.hub.inbox.park(coordinator);
    sweeps(&mut state, 4).await;
    assert!(!state.hub.is_running(coordinator), "stopped by the user");
    state.hub.inbox.unpark(coordinator);

    state.queued.push_back(
        coordinator,
        delivery::prompt_work(SteerSource::User, "Next".into(), false),
    );
    sweeps(&mut state, 4).await;
    assert!(
        !state.hub.is_running(coordinator),
        "its own work comes first"
    );
    assert_eq!(state.queued.len(coordinator), 1);
}

#[tokio::test]
async fn asking_twice_without_a_change_tells_the_channel_once() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    idle_with(
        &fixture,
        &mut state,
        coordinator,
        vec![item("6", "Build the wgpu chat panel")],
    );
    for _ in 0..2 {
        sweeps(&mut state, 3).await;
        assert!(state.hub.is_running(coordinator), "asked");
        finish_ask(&mut state, &mut done, coordinator).await;
    }

    sweeps(&mut state, 3).await;
    assert!(!state.hub.is_running(coordinator), "told, not asked again");
    let told = posts(&fixture, coordinator);
    let stuck: Vec<&String> = told
        .iter()
        .filter(|text| text.starts_with("Nobody has started these todos"))
        .collect();
    assert_eq!(stuck.len(), 1, "{told:?}");
    assert!(
        stuck[0].contains("- [ ] 6: Build the wgpu chat panel\n"),
        "{told:?}"
    );

    sweeps(&mut state, 6).await;
    assert!(!state.hub.is_running(coordinator));
    assert_eq!(posts(&fixture, coordinator).len(), told.len(), "told once");
}

#[tokio::test]
async fn the_sweep_reads_the_todos_a_coordinator_saved() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let saved = SessionCheckpoint::new(
        now_ms(),
        0,
        Vec::new(),
        vec![item("6", "Build the wgpu chat panel")],
        SessionUsage::default(),
    );
    let checkpoints = fixture.hub.factory.checkpoints.as_ref().unwrap();
    checkpoints.save(coordinator, &saved).await.unwrap();
    assert!(!state.idle.contains_key(&coordinator));

    sweeps(&mut state, 3).await;
    assert!(
        state.hub.is_running(coordinator),
        "asked from what it saved"
    );
    let asked = finish_ask(&mut state, &mut done, coordinator).await;
    assert!(
        asked.contains("- [ ] 6: Build the wgpu chat panel\n"),
        "{asked}"
    );
}
