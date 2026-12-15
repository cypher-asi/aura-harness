//! The UI protocol crosses a network (`docs/aura-in-the-cloud.md` P5):
//! every command and event is serde, so the derive covers each variant
//! at compile time; these check the JSON round-trips, that nesting holds,
//! and that the local-only variants refuse to leave the process.

use super::*;

/// `value` through JSON and back, re-serialized: the same JSON.
fn round_trips<T: serde::Serialize + serde::de::DeserializeOwned>(value: &T) {
    let json = serde_json::to_string(value).expect("serializes");
    let back: T = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(serde_json::to_string(&back).expect("again"), json);
}

#[test]
fn commands_round_trip_through_json_nested_too() {
    let commands = vec![
        UiCommand::SetStatus("working".into()),
        UiCommand::AppendText("Hello".into()),
        UiCommand::StartStreaming,
        UiCommand::ShowMessage(MessageData::new(MessageRole::Assistant, "Done.")),
        UiCommand::SetActiveAgent("ab12".into()),
        UiCommand::Complete,
        UiCommand::ForAgent {
            agent_id: "ab12".into(),
            command: Box::new(UiCommand::AppendText("nested".into())),
        },
    ];
    for command in &commands {
        round_trips(command);
    }
}

#[test]
fn events_round_trip_through_json() {
    let events = vec![
        UiEvent::Approve("call-1".into()),
        UiEvent::Cancel("ab12".into()),
        UiEvent::SelectAgent("ab12".into()),
        UiEvent::RefreshAgents,
        UiEvent::Quit,
    ];
    for event in &events {
        round_trips(event);
    }
}

#[test]
fn local_only_variants_never_leave_the_process() {
    let password = UiEvent::LoginCredentials {
        email: "a@b.c".into(),
        password: "hunter2".into(),
    };
    assert!(serde_json::to_string(&password).is_err());
    let secret = UiCommand::CopySecret {
        name: "render".into(),
        value: RevealedSecret::new("rndr_abc"),
    };
    assert!(serde_json::to_string(&secret).is_err());
    let nested = UiCommand::ForAgent {
        agent_id: "ab12".into(),
        command: Box::new(secret),
    };
    assert!(serde_json::to_string(&nested).is_err(), "not even nested");
}
