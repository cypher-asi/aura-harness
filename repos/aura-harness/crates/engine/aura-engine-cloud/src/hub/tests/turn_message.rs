//! The `user_message` a cloud agent's node gets for a turn.

use super::super::request::TurnAsk;
use super::super::turn::TurnPrompt;
use aura_core_protocol::MessageAttachment;
use aura_core_types::AgentId;

fn sent(ask: TurnAsk) -> serde_json::Value {
    let message = TurnPrompt::new(AgentId::generate(), ask).message();
    serde_json::from_str(&message).expect("json")
}

#[test]
fn a_turn_s_attachments_go_with_its_prompt() {
    let attachment = MessageAttachment {
        type_: "file".into(),
        media_type: "application/pdf".into(),
        data: "JVBERg==".into(),
        name: Some("report.pdf".into()),
        source_url: None,
        upload_id: Some("1764590000000-3fa2c1".into()),
        label: Some(1),
        bytes: None,
    };
    let json = sent(TurnAsk {
        prompt: "summarize [file 1]".into(),
        attachments: vec![attachment],
        ..TurnAsk::default()
    });
    assert_eq!(json["type"], "user_message");
    assert_eq!(json["content"], "summarize [file 1]");
    let sent = &json["attachments"][0];
    assert_eq!(sent["type"], "file");
    assert_eq!(sent["data"], "JVBERg==");
    assert_eq!(sent["name"], "report.pdf");
    assert_eq!(sent["upload_id"], "1764590000000-3fa2c1");
    assert_eq!(sent["label"], 1);
}

#[test]
fn a_turn_without_attachments_sends_none() {
    let json = sent(TurnAsk {
        prompt: "hi".into(),
        ..TurnAsk::default()
    });
    assert!(json.get("attachments").is_none(), "{json}");
    assert!(json.get("origin").is_none(), "{json}");
}

#[test]
fn a_turn_tells_the_node_who_its_prompt_is_from() {
    let json = sent(TurnAsk {
        prompt: "Harness notice:\n2 messages arrived while you worked.".into(),
        origin: Some(aura_core_types::PromptOrigin::Harness),
        ..TurnAsk::default()
    });
    assert_eq!(json["origin"], serde_json::json!({"from": "harness"}));
    let json = sent(TurnAsk {
        prompt: "COO7: PQ\n(inbox message 1 from COO7, coordinator)".into(),
        origin: Some(aura_core_types::PromptOrigin::agent(
            Some("ab".into()),
            "COO7",
            "coordinator",
        )),
        ..TurnAsk::default()
    });
    assert_eq!(
        json["origin"],
        serde_json::json!({"from": "agent", "agent_id": "ab", "code": "COO7", "name": "coordinator"})
    );
}
