use super::*;
use aura_ui::events::{MessageData, MessageRole, RevealedSecret};

#[test]
fn frames_round_trip() {
    let hello = ClientFrame::Hello {
        wire: WIRE_VERSION,
        token: "t".into(),
        client: "AURA on laptop".into(),
        drive: true,
        last_seq: Some(7),
    };
    let text = encode(&hello).expect("encodes");
    assert!(text.contains("\"kind\":\"hello\""), "{text}");
    let ClientFrame::Hello {
        last_seq, drive, ..
    } = decode(&text).expect("decodes")
    else {
        panic!("not a hello");
    };
    assert_eq!((last_seq, drive), (Some(7), true));
    let event = ClientFrame::Event {
        event: UiEvent::SelectAgent("ab12".into()),
    };
    assert!(matches!(
        decode(&encode(&event).expect("e")).expect("d"),
        ClientFrame::Event { .. }
    ));
    let command = HubFrame::Command {
        seq: 3,
        command: UiCommand::ShowMessage(MessageData::new(MessageRole::Assistant, "hi")),
    };
    assert!(matches!(
        decode(&encode(&command).expect("e")).expect("d"),
        HubFrame::Command { seq: 3, .. }
    ));
}

#[test]
fn frames_over_the_limit_are_refused_both_ways() {
    let big = HubFrame::Command {
        seq: 1,
        command: UiCommand::AppendText("x".repeat(MAX_FRAME)),
    };
    assert!(matches!(encode(&big), Err(WireError::TooLarge(_))));
    let text = "x".repeat(MAX_FRAME + 1);
    assert!(matches!(
        decode::<ClientFrame>(&text),
        Err(WireError::TooLarge(_))
    ));
    assert!(matches!(
        decode::<ClientFrame>("{}"),
        Err(WireError::Json(_))
    ));
}

#[test]
fn different_versions_refuse_each_other_and_say_who_updates() {
    assert!(refusal(WIRE_VERSION, WIRE_VERSION).is_none());
    let Some(HubFrame::Refused { update, reason }) = refusal(1, 2) else {
        panic!("not refused");
    };
    assert_eq!(update, Some(Update::Client));
    assert!(reason.contains("update this app"), "{reason}");
    let Some(HubFrame::Refused { update, .. }) = refusal(3, 2) else {
        panic!("not refused");
    };
    assert_eq!(update, Some(Update::Hub));
}

#[test]
fn the_ring_replays_what_was_missed_or_everything_when_too_far_behind() {
    let mut replay = Replay::with_capacity(3);
    for n in 1..=5 {
        let (seq, _) = replay
            .push(UiCommand::SetStatus(format!("{n}")))
            .expect("kept");
        assert_eq!(seq, n);
    }
    let seqs = |missed: &[(u64, String)]| missed.iter().map(|(s, _)| *s).collect::<Vec<_>>();
    let Missed::After(after) = replay.missed(Some(3)) else {
        panic!("within the ring");
    };
    assert_eq!(seqs(&after), [4, 5]);
    let Missed::After(none) = replay.missed(Some(5)) else {
        panic!("up to date");
    };
    assert!(none.is_empty());
    let Missed::FromStart(all) = replay.missed(Some(1)) else {
        panic!("too far behind");
    };
    assert_eq!(seqs(&all), [3, 4, 5]);
    assert!(matches!(replay.missed(None), Missed::FromStart(_)));
}

#[test]
fn a_local_only_command_is_dropped_not_sent() {
    let mut replay = Replay::new();
    let secret = UiCommand::CopySecret {
        name: "render".into(),
        value: RevealedSecret::new("rndr_abc"),
    };
    assert!(replay.push(secret).is_none());
    assert_eq!(
        replay.push(UiCommand::Complete).map(|(seq, _)| seq),
        Some(1),
        "no gap"
    );
}

/// The events that would run a process on the hub, as a client would
/// write them.
fn process_events() -> Vec<UiEvent> {
    vec![
        UiEvent::RunCommand {
            agent_id: "ab12".into(),
            command: "touch /tmp/owned".into(),
            cols: 80,
        },
        UiEvent::Terminal(aura_ui::events::TerminalRequest::Open {
            agent_id: "ab12".into(),
            cols: 80,
            rows: 24,
        }),
    ]
}

#[test]
fn events_that_run_a_process_on_the_hub_are_left_out_of_the_wire() {
    for event in process_events() {
        assert!(refused_on_hub(&event).is_some(), "{event:?}");
        let frame = ClientFrame::Event {
            event: event.clone(),
        };
        assert!(encode(&frame).is_err(), "encoded {event:?}");
        // A client that writes the frame itself gets nothing in either.
        let body = serde_json::to_value(&event).expect("the event alone serializes");
        let text = serde_json::json!({ "kind": "event", "event": body }).to_string();
        assert!(decode::<ClientFrame>(&text).is_err(), "decoded {text}");
    }
}

#[test]
fn a_file_attached_by_its_path_never_crosses_the_wire() {
    use aura_ui::events::{Attachment, AttachmentData, AttachmentKind};
    let message = |data: AttachmentData| UiEvent::UserMessage {
        agent_id: "ab12".into(),
        text: "see [file 1]".into(),
        shown: false,
        attachments: vec![Attachment {
            kind: AttachmentKind::File,
            name: "passwd".into(),
            media_type: "application/octet-stream".into(),
            data,
            label: 1,
        }],
    };
    // A path would name a file on the hub: it neither encodes...
    let by_path = message(AttachmentData::File {
        path: "/etc/passwd".into(),
        bytes: 5,
    });
    assert!(matches!(
        encode(&ClientFrame::Event { event: by_path }),
        Err(WireError::Json(_))
    ));
    // ...nor reads back from a client that writes the frame itself.
    let small = message(vec![1_u8, 2, 3].into());
    let mut body = serde_json::to_value(&small).expect("serializes");
    let text = serde_json::json!({ "kind": "event", "event": body.clone() }).to_string();
    assert!(decode::<ClientFrame>(&text).is_ok(), "bytes still cross");
    let data = body
        .pointer_mut("/UserMessage/attachments/0/data")
        .expect("the attachment's data");
    *data = serde_json::json!({ "File": { "path": "/etc/passwd", "bytes": 5 } });
    let text = serde_json::json!({ "kind": "event", "event": body }).to_string();
    assert!(decode::<ClientFrame>(&text).is_err(), "decoded {text}");
}

#[test]
fn other_events_still_cross_the_wire() {
    let event = UiEvent::StopCommand("ab12".into());
    assert!(refused_on_hub(&event).is_none());
    let text = encode(&ClientFrame::Event { event }).expect("encodes");
    assert!(matches!(
        decode::<ClientFrame>(&text).expect("decodes"),
        ClientFrame::Event {
            event: UiEvent::StopCommand(_)
        }
    ));
}
