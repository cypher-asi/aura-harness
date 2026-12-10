//! Agents a restart brings back come back one at a time
//! (`event_loop::restart_pace`): the next one starts once the one before
//! has loaded, and one with nothing to load doesn't hold it up.

use super::inbox_restart::restart;
use super::*;
use crate::event_loop::inbox as owed;
use crate::event_loop::restart_pace;
use crate::event_loop::turns::{Prompt, Work};

/// A message the mock model holds until the test lets it go.
fn slow(text: &str) -> Work {
    Work::Prompt {
        prompt: Prompt::typed(format!("slow {text}"), Vec::new()),
        shown: true,
    }
}

/// Which of `agents` run.
fn running(state: &LoopState<'_>, agents: [AgentId; 2]) -> Vec<AgentId> {
    agents
        .into_iter()
        .filter(|agent| state.hub.is_running(*agent))
        .collect()
}

#[tokio::test]
async fn restored_queues_start_one_agent_at_a_time() {
    let (fixture, _commands) = fixture();
    // As the harness wires it: a turn's first event reaches the hub.
    fixture.hub.factory.hub.set(&fixture.hub);
    let (first, second) = (fixture.first, fixture.second);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    state.queued.push_back(first, slow("first's work"));
    state.queued.push_back(second, slow("second's work"));
    let resume = restart(&mut state, &mut notices).await;

    let hub = Arc::clone(&state.hub);
    hub.restart_pace.set_paced(true);
    owed::resume_saved(&mut state, resume).await;
    let [started] = running(&state, [first, second])[..] else {
        panic!("one agent at a time");
    };
    let other = if started == first { second } else { first };
    assert_eq!(state.queued.len(other), 1, "its work waits its turn");
    assert_eq!(hub.restart_pace.loading(), Some(started));

    // Its model call answers: its first event says it loaded.
    fixture.gate.add_permits(1);
    tokio::time::timeout(Duration::from_secs(10), hub.restart_pace.due())
        .await
        .expect("the first one loads");
    restart_pace::start_next(&mut state).await;
    assert!(state.hub.is_running(other), "the next starts then");
    assert_eq!(hub.restart_pace.waiting(), 0);

    fixture.gate.add_permits(1);
    for _ in 0..2 {
        let finished = next_done(&mut done).await;
        handle_work_done(&mut state, finished).await;
    }
    assert_eq!(hub.restart_pace.loading(), None);
}

#[tokio::test]
async fn an_agent_busy_when_its_turn_comes_does_not_hold_up_the_next() {
    let (fixture, _commands) = fixture();
    let (first, second) = (fixture.first, fixture.second);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    state.queued.push_back(first, slow("first's work"));
    state.queued.push_back(second, slow("second's work"));
    let resume = restart(&mut state, &mut notices).await;
    // The user's own message starts the first before its turn comes.
    handle_ui_event(&mut state, message(first, "slow typed", true), &links).await;
    assert!(state.hub.is_running(first));

    let hub = Arc::clone(&state.hub);
    hub.restart_pace.set_paced(true);
    owed::resume_saved(&mut state, resume).await;
    assert!(state.hub.is_running(second), "not held up by the busy one");
    assert_eq!(hub.restart_pace.loading(), Some(second));
    assert!(state.queued.len(first) > 0, "the first's work waits for it");
}
