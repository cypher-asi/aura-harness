//! Text sent into a cloud agent's turn under way reaches its node's model,
//! and what the hub copies here at the turn's end holds it.

use super::*;
use aura_engine_cloud::hub::{TurnAsk, WORKING};
use tokio::sync::mpsc::Receiver;

/// Long enough that the turn still waits on its model when text is sent.
const MODEL_LATENCY_MS: u64 = 600;
const INPUT: &str = "[harness] main moved: rebase first.";

/// [`INPUT`] for the turn, as a notice sends it.
fn input() -> aura_core_protocol::TurnInput {
    aura_core_protocol::TurnInput {
        content: INPUT.into(),
        origin: None,
        stop_commands: false,
    }
}

/// Start a turn on `p`'s machine; its events, once its prompt went out.
async fn working(p: &Placed) -> Receiver<RemoteEvent> {
    let ask = TurnAsk {
        prompt: "fix the build".into(),
        model: Some("mock-model".into()),
        ..Default::default()
    };
    let mut events = p.hub.run_turn(p.agent, ask, CancellationToken::new());
    loop {
        match events.recv().await.expect("the turn runs") {
            RemoteEvent::Status(status) if status == WORKING => return events,
            RemoteEvent::Failed(err) => panic!("the turn failed: {err}"),
            _ => {}
        }
    }
}

/// Whether the turn `events` streams ends done, once its hub let go of it.
async fn ends_done(mut events: Receiver<RemoteEvent>) -> bool {
    let mut done = false;
    while let Some(event) = events.recv().await {
        match event {
            RemoteEvent::Done(_) => done = true,
            RemoteEvent::Failed(err) => panic!("the turn failed: {err}"),
            _ => {}
        }
    }
    done
}

#[tokio::test]
async fn text_sent_into_a_running_turn_is_in_what_its_end_copies_here() {
    let p = placed_slow(MODEL_LATENCY_MS).await;
    let sessions = Checkpoints::new(p.hub_dir.path());
    p.hub.attach_sessions(sessions.clone());
    p.import().await;

    let events = working(&p).await;
    assert!(
        p.hub.send_into_turn(p.agent, input()),
        "its node takes text mid-turn"
    );
    assert!(ends_done(events).await, "the turn ends");
    assert!(
        !p.hub.send_into_turn(p.agent, input()),
        "no turn is under way now"
    );

    let copied = sessions
        .load_current(p.agent)
        .expect("its session is copied here");
    assert!(
        aura_agent::took_input(&copied.messages, INPUT),
        "{:?}",
        texts(&copied.messages)
    );
    let record = hooks::store(&p.hub)
        .scan_record(p.agent, 1, 1_000)
        .expect("scan");
    assert!(
        record.iter().any(|entry| {
            entry.tx.tx_type == TransactionType::UserPrompt
                && String::from_utf8_lossy(&entry.tx.payload).contains(INPUT)
        }),
        "the record copied here holds it"
    );
    p.hub.shutdown();
}
