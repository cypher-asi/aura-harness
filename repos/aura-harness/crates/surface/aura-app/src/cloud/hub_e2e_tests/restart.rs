//! A machine works on while no hub watches it (Aura quit or crashed):
//! the next hub follows the turn it was asked for to its end, and copies
//! what the machine made meanwhile.

use super::*;
use crate::event_loop::agent_events::AgentUi;
use aura_core_types::time::now_ms;
use aura_engine_cloud::hub::{TurnAsk, TurnMark, RECONNECTED, WORKING};
use aura_engine_cloud::{BootEvent, BootStage, StageState};
use aura_ui::events::BootUpdate;
use aura_ui::UiCommand;

/// Long enough that the turn still runs when its hub goes.
const MODEL_LATENCY_MS: u64 = 1_500;
/// How long a followed turn may take to end.
const PATIENCE: Duration = Duration::from_secs(30);

fn ask() -> TurnAsk {
    TurnAsk {
        prompt: "fix the build".into(),
        model: Some("mock-model".into()),
        ..Default::default()
    }
}

/// Start a turn on `p`'s machine and stop the hub once the prompt went
/// out, as Aura quitting does. Returns the turn's mark.
pub(super) async fn left_running(p: &Placed) -> TurnMark {
    let mut events = p.hub.run_turn(p.agent, ask(), CancellationToken::new());
    loop {
        match events.recv().await.expect("the turn runs") {
            RemoteEvent::Status(status) if status == WORKING => break,
            RemoteEvent::Failed(err) => panic!("the turn failed: {err}"),
            _ => {}
        }
    }
    p.hub.shutdown();
    while let Some(event) = events.recv().await {
        assert!(
            !matches!(event, RemoteEvent::Done(_) | RemoteEvent::Failed(_)),
            "the hub let go of the turn as it ran: {event:?}"
        );
    }
    p.hub
        .placed_agent(p.agent)
        .and_then(|placed| placed.turn)
        .expect("the turn is marked")
}

/// How the turn `events` follows ended; it streams nothing of its reply
/// until it caught up on what the machine did while no hub watched.
async fn ending(events: &mut tokio::sync::mpsc::Receiver<RemoteEvent>) -> RemoteEvent {
    let followed = async {
        let mut end = None;
        let mut caught_up = false;
        while let Some(event) = events.recv().await {
            match event {
                RemoteEvent::CaughtUp => caught_up = true,
                RemoteEvent::Text(_) | RemoteEvent::ToolStart { .. } if !caught_up => {
                    panic!("a followed turn's chat comes from its record until it caught up: {event:?}")
                }
                event @ (RemoteEvent::Done(_) | RemoteEvent::Failed(_)) => end = Some(event),
                _ => {}
            }
        }
        end
    };
    tokio::time::timeout(PATIENCE, followed)
        .await
        .expect("the followed turn ends")
        .expect("with an end")
}

/// Whether `store` holds a reply of `agent` after `head`.
fn replied_after(store: &dyn Store, agent: AgentId, head: u64) -> bool {
    store
        .scan_record(agent, head + 1, 1_000)
        .expect("scan")
        .iter()
        .any(|entry| entry.tx.tx_type == TransactionType::AgentMsg)
}

#[tokio::test]
async fn a_turn_left_running_is_followed_to_its_end_by_the_next_hub() {
    let p = placed_slow(MODEL_LATENCY_MS).await;
    p.import().await;
    let mark = left_running(&p).await;
    let saved = std::fs::read_to_string(p.hub_dir.path().join("cloud/placements.json"))
        .expect("placements");
    assert!(saved.contains(&mark.run_id), "the mark outlives the hub");
    assert_eq!(mark.label, "fix the build");

    let hub = p.restarted().await;
    assert_eq!(hub.unfinished_turns(), vec![(p.agent, mark.clone())]);
    let mut events = hub.follow_turn(p.agent, mark.clone(), CancellationToken::new());

    let end = ending(&mut events).await;
    assert!(matches!(end, RemoteEvent::Done(_)), "{end:?}");
    assert!(
        hub.unfinished_turns().is_empty(),
        "its mark goes once it ended"
    );
    assert!(
        replied_after(hooks::store(&hub).as_ref(), p.agent, mark.head),
        "its reply was copied here"
    );
    hub.shutdown();
}

#[tokio::test]
async fn a_turn_that_ended_while_no_hub_watched_ends_as_its_record_says() {
    let p = placed_slow(MODEL_LATENCY_MS).await;
    p.import().await;
    let node = hooks::node(&p.hub, &p.agent.to_hex()).expect("node");
    let mark = left_running(&p).await;
    let mut alone = false;
    for _ in 0..200 {
        alone = replied_after(p.node.store.as_ref(), p.agent, mark.head);
        if alone {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(alone, "the node finished the turn on its own");
    node.stop_run(&mark.run_id).await.expect("its run let go");

    let hub = p.restarted().await;
    let mut events = hub.follow_turn(p.agent, mark.clone(), CancellationToken::new());

    let RemoteEvent::Done(usage) = ending(&mut events).await else {
        panic!("it replied, so it is done");
    };
    assert_eq!(
        *usage,
        aura_core_protocol::SessionUsage::default(),
        "no stream told its usage"
    );
    assert!(hub.unfinished_turns().is_empty());
    assert!(replied_after(
        hooks::store(&hub).as_ref(),
        p.agent,
        mark.head
    ));
    hub.shutdown();
}

#[tokio::test]
async fn what_a_machine_made_while_no_hub_watched_is_copied_when_the_next_starts() {
    let p = placed(CloudConfig::defaults()).await;
    p.hub.shutdown();
    p.write_on_node(1, 3);

    let hub = p.restarted().await;

    assert_eq!(hooks::catch_up_due(&hub), vec![p.agent.to_hex()]);
    assert!(p.copied_up_to(3).await, "copied with no turn to follow");
    hub.shutdown();
}

#[tokio::test]
async fn a_machine_put_to_sleep_with_all_of_it_copied_is_left_asleep_by_the_next_hub() {
    let p = placed(CloudConfig::defaults()).await;
    repo(&p.node_dir.path().join("ws"), "one\n");
    p.write_on_node(1, 2);
    p.hub.sleep(p.agent).await.expect("slept");
    assert!(
        p.hub
            .placed_agent(p.agent)
            .and_then(|placed| placed.slept_ms)
            .is_some(),
        "all of it was copied before it slept"
    );
    p.hub.shutdown();

    let hub = p.restarted().await;
    assert!(hooks::catch_up_due(&hub).is_empty(), "nothing new on it");
    hub.shutdown();

    let mut reached = p.fake.machine(MACHINE).expect("machine");
    reached.last_connected_ms = now_ms() + 60_000;
    p.fake.insert_machine(reached);
    let hub = p.restarted().await;
    assert_eq!(
        hooks::catch_up_due(&hub),
        vec![p.agent.to_hex()],
        "something reached it after it slept"
    );
    hub.shutdown();
}

#[tokio::test]
async fn a_turn_whose_stream_dropped_is_followed_once_and_ends_once_across_reopens() {
    let p = placed_slow(MODEL_LATENCY_MS).await;
    p.import().await;
    // Its stream drops mid-turn as Aura quits.
    let mark = left_running(&p).await;

    let hub = p.restarted().await;
    assert_eq!(
        hub.unfinished_turns(),
        vec![(p.agent, mark.clone())],
        "one turn to follow"
    );
    let mut events = hub.follow_turn(p.agent, mark, CancellationToken::new());
    let ends = tokio::time::timeout(PATIENCE, async {
        let mut ends = Vec::new();
        while let Some(event) = events.recv().await {
            if matches!(event, RemoteEvent::Done(_) | RemoteEvent::Failed(_)) {
                ends.push(event);
            }
        }
        ends
    })
    .await
    .expect("the followed turn ends");
    assert!(
        matches!(ends.as_slice(), [RemoteEvent::Done(_)]),
        "one end: {ends:?}"
    );
    hub.shutdown();

    // Reopened again: nothing is left to follow, so nothing ends twice.
    let again = p.restarted().await;
    assert!(again.unfinished_turns().is_empty());
    again.shutdown();
}

/// Long enough that the turn is still mid-step once the next hub has
/// reconnected to it.
const MID_STEP_LATENCY_MS: u64 = 5_000;

/// What `ui`'s agent's chat was sent, unwrapped.
fn chat_commands(chat: &mut tokio::sync::mpsc::Receiver<UiCommand>) -> Vec<UiCommand> {
    let mut sent = Vec::new();
    while let Ok(command) = chat.try_recv() {
        match command {
            UiCommand::ForAgent { command, .. } => sent.push(*command),
            other => sent.push(other),
        }
    }
    sent
}

/// Where in `said` the first event `is` holds of sits.
fn position(said: &[RemoteEvent], is: impl Fn(&RemoteEvent) -> bool) -> Option<usize> {
    said.iter().position(is)
}

/// `said`, short enough to read in a failure: an end's usage left out.
pub(super) fn brief(said: &[RemoteEvent]) -> Vec<String> {
    said.iter()
        .map(|event| match event {
            RemoteEvent::Done(_) => "Done".to_string(),
            other => format!("{other:?}"),
        })
        .collect()
}

/// Follow `mark` on `hub` through the app's chat for a followed turn.
/// Returns what the hub said and what the chat was sent.
pub(super) async fn follow_in_chat(
    hub: &Arc<CloudHub>,
    agent: AgentId,
    mark: TurnMark,
) -> (Vec<RemoteEvent>, Vec<UiCommand>) {
    let mut from_hub = hub.follow_turn(agent, mark, CancellationToken::new());
    let (relay_tx, mut relayed) = tokio::sync::mpsc::channel(256);
    let said = tokio::spawn(async move {
        let mut said = Vec::new();
        while let Some(event) = from_hub.recv().await {
            said.push(event.clone());
            if relay_tx.send(event).await.is_err() {
                break;
            }
        }
        said
    });
    let (ui_tx, mut chat) = tokio::sync::mpsc::channel(1024);
    let ui = AgentUi::new(ui_tx, agent);
    let shown = crate::event_loop::forward_followed(&ui, &mut relayed);
    tokio::time::timeout(PATIENCE, shown)
        .await
        .expect("the followed turn ends");
    let said = said.await.expect("relayed");
    (said, chat_commands(&mut chat))
}

/// How many boot consoles `sent` began.
fn consoles(sent: &[UiCommand]) -> usize {
    sent.iter()
        .filter(|c| {
            matches!(
                c,
                UiCommand::Boot {
                    update: BootUpdate::Begin { .. },
                    ..
                }
            )
        })
        .count()
}

#[tokio::test]
async fn a_turn_followed_after_a_reopen_reconnects_once_then_streams_live() {
    let p = placed_slow(MID_STEP_LATENCY_MS).await;
    p.import().await;
    // Aura quits mid-turn, then opens again.
    let mark = left_running(&p).await;
    let hub = p.restarted().await;
    let (said, sent) = follow_in_chat(&hub, p.agent, mark).await;
    let shown = brief(&said);

    assert_eq!(consoles(&sent), 1, "one reconnect, one console: {shown:?}");
    let at = |is: fn(&RemoteEvent) -> bool, what: &str| {
        position(&said, is).unwrap_or_else(|| panic!("never {what}: {shown:?}"))
    };
    let reattached = at(
        |e| {
            matches!(
                e,
                RemoteEvent::Boot(BootEvent::Stage {
                    stage: BootStage::Reattach,
                    state: StageState::Done { .. },
                })
            )
        },
        "reattached",
    );
    let reconnected = at(
        |e| matches!(e, RemoteEvent::Status(s) if s == RECONNECTED),
        "reconnected",
    );
    let caught_up = at(|e| matches!(e, RemoteEvent::CaughtUp), "caught up");
    let streamed = at(|e| matches!(e, RemoteEvent::Text(_)), "streamed its reply");
    let done = at(|e| matches!(e, RemoteEvent::Done(_)), "ended");
    assert!(
        reattached < reconnected && reconnected < caught_up,
        "{shown:?}"
    );
    assert!(caught_up < streamed && streamed < done, "{shown:?}");
    assert!(
        sent.iter()
            .any(|c| matches!(c, UiCommand::AppendText(text) if text.contains("done"))),
        "the chat shows the reply as it streams"
    );
    assert!(
        hub.unfinished_turns().is_empty(),
        "its mark goes once it ended"
    );
    hub.shutdown();
}

/// A node model that notes, at its first call (once the node got the
/// prompt), whether the hub's saved placements mark a turn.
struct MarkSeer {
    reply: aura_model::MockProvider,
    placements: Arc<Mutex<Option<PathBuf>>>,
    marked: Arc<Mutex<Option<bool>>>,
}

#[async_trait::async_trait]
impl aura_model::ModelProvider for MarkSeer {
    fn name(&self) -> &'static str {
        "mock"
    }

    async fn complete(
        &self,
        request: aura_model::ModelRequest,
    ) -> Result<aura_model::ModelResponse, aura_model::ReasonerError> {
        let path = self.placements.lock().clone();
        if let Some(path) = path {
            let saved = std::fs::read_to_string(path).unwrap_or_default();
            self.marked
                .lock()
                .get_or_insert(saved.contains("\"run_id\""));
        }
        self.reply.complete(request).await
    }

    async fn health_check(&self) -> bool {
        true
    }
}

#[tokio::test]
async fn a_turn_is_marked_before_its_machine_gets_the_prompt() {
    let placements = Arc::new(Mutex::new(None));
    let marked = Arc::new(Mutex::new(None));
    let model = MarkSeer {
        reply: aura_model::MockProvider::simple_response("done"),
        placements: Arc::clone(&placements),
        marked: Arc::clone(&marked),
    };
    let node_dir = tempfile::tempdir().expect("tempdir");
    let node = TestNode::serve_with(node_dir.path(), Arc::new(model)).await;
    let p = placed_on(
        CloudConfig::defaults(),
        TestNode::exec_handler,
        (node, node_dir),
    )
    .await;
    p.import().await;
    *placements.lock() = Some(p.hub_dir.path().join("cloud/placements.json"));

    let mut events = p.hub.run_turn(p.agent, ask(), CancellationToken::new());
    let ran = tokio::time::timeout(PATIENCE, async {
        while let Some(event) = events.recv().await {
            if let RemoteEvent::Failed(err) = event {
                panic!("the turn failed: {err}");
            }
        }
    });
    ran.await.expect("the turn ends");
    assert_eq!(
        *marked.lock(),
        Some(true),
        "a hub dying as it sent the prompt leaves the turn marked"
    );
    assert!(
        p.hub.unfinished_turns().is_empty(),
        "its end clears the mark"
    );
}
