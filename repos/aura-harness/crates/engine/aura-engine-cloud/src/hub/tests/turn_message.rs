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
}
