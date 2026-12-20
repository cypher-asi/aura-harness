//! Text sent into a cloud agent's turn under way goes only to a turn the
//! hub streams, on a node that named `turn_input` when claimed.

use super::super::turn_input::input_frame;
use super::*;
use crate::fleet::CLAIM_COMMAND;
use aura_core_protocol::cloud::{NodeClaim, NODE_PROTOCOL, TURN_INPUT};
use aura_core_protocol::TurnInput;
use aura_core_types::PromptOrigin;
use tokio_tungstenite::tungstenite::Message;

/// A hub with an agent on a machine whose node, claimed, named `features`.
pub(super) async fn claimed_naming(
    features: &[&str],
) -> (Arc<CloudHub>, tempfile::TempDir, AgentId) {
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

/// Input of `content` from `origin` that leaves the turn's commands
/// running.
fn text(content: &str, origin: Option<PromptOrigin>) -> TurnInput {
    TurnInput {
        content: content.into(),
        origin: origin.map(Into::into),
        stop_commands: false,
    }
}

#[tokio::test]
async fn text_goes_only_into_a_streamed_turn() {
    let (hub, _dir, agent) = claimed_naming(&[TURN_INPUT]).await;
    assert!(
        !hub.send_into_turn(agent, text("early", None)),
        "no turn under way"
    );

    let mut streamed = hub.streaming_turn(&agent.to_hex(), "run-1".into());
    let origin = Some(PromptOrigin::agent(None, "COO2", "coordinator"));
    assert!(hub.send_into_turn(agent, text("rebase first", origin.clone())));
    assert_eq!(
        streamed.input.try_recv().ok(),
        Some(text("rebase first", origin))
    );

    drop(streamed);
    assert!(
        !hub.send_into_turn(agent, text("late", None)),
        "the turn's stream ended"
    );
}

#[tokio::test]
async fn a_node_that_never_named_turn_input_gets_none() {
    let (hub, _dir, agent) = claimed_naming(&[]).await;
    let _streamed = hub.streaming_turn(&agent.to_hex(), "run-1".into());
    assert!(!hub.send_into_turn(agent, text("rebase first", None)));
}

#[test]
fn the_frame_gives_the_run_s_turn_the_text() {
    let json = |input| {
        let Message::Text(frame) = input_frame(input) else {
            panic!("a text frame");
        };
        serde_json::from_str::<serde_json::Value>(&frame).expect("json")
    };
    assert_eq!(
        json(text("rebase first", None)),
        serde_json::json!({"type": "turn_input", "content": "rebase first", "stop_commands": false})
    );
    let from_the_user = TurnInput {
        stop_commands: true,
        ..text("stop and commit", Some(PromptOrigin::Harness))
    };
    assert_eq!(
        json(from_the_user),
        serde_json::json!({
            "type": "turn_input",
            "content": "stop and commit",
            "origin": {"from": "harness"},
            "stop_commands": true,
        }),
        "the node is told who the text is from and to stop its commands"
    );
}
