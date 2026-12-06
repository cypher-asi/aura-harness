//! Text sent into a cloud agent's turn under way goes only to a turn the
//! hub streams, on a node that named `turn_input` when claimed.

use super::super::turn_input::input_frame;
use super::*;
use crate::fleet::CLAIM_COMMAND;
use aura_core_protocol::cloud::{NodeClaim, NODE_PROTOCOL, TURN_INPUT};
use aura_core_protocol::TurnInput;
use tokio_tungstenite::tungstenite::Message;

/// A hub with an agent on a machine whose node, claimed, named `features`.
async fn claimed_naming(features: &[&str]) -> (Arc<CloudHub>, tempfile::TempDir, AgentId) {
    let (hub, fake, dir) = hub();
    let features: Vec<String> = features.iter().map(|name| (*name).to_string()).collect();
    fake.on_exec(Arc::new(move |_, command, stdin| {
        if command != CLAIM_COMMAND {
            return crate::ExecOutput::default();
        }
        let claim: NodeClaim = serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
        let answer = serde_json::json!({
            "node_id": claim.node_id,
            "port": 8080,
            "sealed": 0,
            "protocol": NODE_PROTOCOL,
            "features": features,
        });
        crate::ExecOutput {
            exit_code: 0,
            stdout: serde_json::to_vec(&answer).expect("json"),
            stderr: Vec::new(),
        }
    }));
    let agent = AgentId::generate();
    adopt_machine(&hub, &fake, agent, dir.path(), None).await;
    hub.fleet.claim(&agent.to_hex(), &[]).await.expect("claim");
    (hub, dir, agent)
}

/// Input of `content` that leaves the turn's commands running.
fn text(content: &str) -> TurnInput {
    TurnInput {
        content: content.into(),
        stop_commands: false,
    }
}

#[tokio::test]
async fn text_goes_only_into_a_streamed_turn() {
    let (hub, _dir, agent) = claimed_naming(&[TURN_INPUT]).await;
    assert!(
        !hub.send_into_turn(agent, text("early")),
        "no turn under way"
    );

    let mut streamed = hub.streaming_turn(&agent.to_hex(), "run-1".into());
    assert!(hub.send_into_turn(agent, text("rebase first")));
    assert_eq!(streamed.input.try_recv().ok(), Some(text("rebase first")));

    drop(streamed);
    assert!(
        !hub.send_into_turn(agent, text("late")),
        "the turn's stream ended"
    );
}

#[tokio::test]
async fn a_node_that_never_named_turn_input_gets_none() {
    let (hub, _dir, agent) = claimed_naming(&[]).await;
    let _streamed = hub.streaming_turn(&agent.to_hex(), "run-1".into());
    assert!(!hub.send_into_turn(agent, text("rebase first")));
}

#[test]
fn the_frame_gives_the_run_s_turn_the_text() {
    let input = TurnInput {
        content: "rebase first".into(),
        stop_commands: true,
    };
    let Message::Text(frame) = input_frame(input) else {
        panic!("a text frame");
    };
    let json: serde_json::Value = serde_json::from_str(&frame).expect("json");
    let expected = serde_json::json!({
        "type": "turn_input",
        "content": "rebase first",
        "stop_commands": true,
    });
    assert_eq!(json, expected);
}
