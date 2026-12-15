use crate::client::origin_url;
use crate::*;
use serde_json::json;

#[test]
fn a_state_round_trips_and_an_older_one_reads_with_defaults() {
    let state = DeviceState {
        protocol: PROTOCOL,
        name: "AURA on studio".to_string(),
        published_ms: 1_700_000_000_000,
        channels: vec![Channel {
            id: "c1".to_string(),
            slug: "release".to_string(),
            title: "Release".to_string(),
            busy: true,
            messages: vec![
                Message {
                    author: Author::User,
                    text: "ship it".to_string(),
                    at_ms: Some(1),
                },
                Message {
                    author: Author::Agent {
                        name: "RUS773".to_string(),
                    },
                    text: "on it".to_string(),
                    at_ms: None,
                },
            ],
            streaming: "Work".to_string(),
            approvals: vec![Approval {
                id: "r1".to_string(),
                tool: "run_command".to_string(),
                description: "cargo test".to_string(),
            }],
        }],
    };
    let text = serde_json::to_string(&state).unwrap();
    assert_eq!(serde_json::from_str::<DeviceState>(&text).unwrap(), state);

    let older = json!({ "protocol": 1, "name": "old", "published_ms": 5,
        "channels": [{ "id": "c", "slug": "s", "title": "t" }] });
    let read: DeviceState = serde_json::from_value(older).unwrap();
    assert!(read.channels[0].messages.is_empty() && !read.channels[0].busy);
}

#[test]
fn commands_have_a_stable_wire_shape() {
    let cases = [
        (
            Command::Send {
                channel: "c1".to_string(),
                text: "hi".to_string(),
            },
            json!({ "type": "send", "channel": "c1", "text": "hi" }),
        ),
        (
            Command::Approve {
                request: "r".to_string(),
            },
            json!({ "type": "approve", "request": "r" }),
        ),
        (
            Command::Deny {
                request: "r".to_string(),
            },
            json!({ "type": "deny", "request": "r" }),
        ),
        (
            Command::Stop {
                channel: "c1".to_string(),
            },
            json!({ "type": "stop", "channel": "c1" }),
        ),
    ];
    for (command, wire) in cases {
        assert_eq!(serde_json::to_value(&command).unwrap(), wire);
        assert_eq!(serde_json::from_value::<Command>(wire).unwrap(), command);
    }
}

#[test]
fn long_text_is_cut_on_a_character_boundary() {
    let long = "é".repeat(MAX_TEXT_BYTES);
    let start = clip_start(&long);
    let end = clip_end(&long);
    assert!(start.len() <= MAX_TEXT_BYTES && start.ends_with('…'));
    assert!(end.len() <= MAX_TEXT_BYTES && end.starts_with('…'));
    assert_eq!(clip_start("short"), "short");
    assert_eq!(clip_end("short"), "short");
}

#[test]
fn tokens_go_only_to_a_plain_https_or_loopback_origin() {
    for refused in [
        "http://example.org",
        "https://u:p@example.org",
        "https://example.org/x",
        "https://example.org/?q=1",
        "file:///tmp",
        "not a url",
    ] {
        assert!(origin_url(refused).is_none(), "{refused}");
    }
    for allowed in [
        "https://aura-api.onrender.com",
        "http://127.0.0.1:8080",
        "http://localhost:8080/",
    ] {
        assert!(origin_url(allowed).is_some(), "{allowed}");
    }
}

#[test]
fn a_never_signed_in_404_says_to_sign_in() {
    let missing = RelayError::Status {
        status: 404,
        code: "NOT_FOUND".to_string(),
    };
    assert!(missing.needs_sign_in());
    assert!(!RelayError::Unauthorized.needs_sign_in());
}
