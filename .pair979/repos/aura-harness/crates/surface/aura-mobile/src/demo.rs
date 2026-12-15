//! The demo: one desktop with two channels and no network, for the
//! preview window (`--demo`), the iPhone's UI test (`--demo`) and
//! screenshots. Commands act on the fixture as a desktop would.

use aura_ui_relay::{Approval, Author, Channel, Command, Device, DeviceState, Message, PROTOCOL};
use uuid::Uuid;

/// The demo desktop's id.
pub(crate) const DESKTOP: Uuid = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0001);

fn message(author: Author, text: &str, at_ms: u64) -> Message {
    Message {
        author,
        text: text.to_string(),
        at_ms: Some(at_ms),
    }
}

fn agent(name: &str) -> Author {
    Author::Agent {
        name: name.to_string(),
    }
}

fn engineering() -> Channel {
    Channel {
        id: "engineering".to_string(),
        slug: "engineering".to_string(),
        title: "Engineering".to_string(),
        busy: true,
        messages: vec![
            message(
                Author::User,
                "Ship the phone app once the tests pass.",
                1_000,
            ),
            message(
                Author::Coordinator,
                "On it. RUS773 is running the iOS checks; I'll post when they are green.",
                2_000,
            ),
            message(agent("RUS773"), "Renderer tests pass on lavapipe.", 3_000),
            message(
                Author::Tool {
                    name: "run_command".to_string(),
                },
                "run_command",
                4_000,
            ),
        ],
        streaming: "The merge queue took the branch".to_string(),
        approvals: vec![Approval {
            id: "demo-approval".to_string(),
            tool: "run_command".to_string(),
            description: "cargo test -p aura-mobile".to_string(),
        }],
    }
}

fn design() -> Channel {
    Channel {
        id: "design".to_string(),
        slug: "design".to_string(),
        title: "Design".to_string(),
        busy: false,
        messages: vec![message(
            Author::Coordinator,
            "The phone uses the same palette as the desktop.",
            5_000,
        )],
        streaming: String::new(),
        approvals: Vec::new(),
    }
}

/// The demo's desktops.
pub(crate) fn desktops() -> Vec<Device> {
    vec![Device {
        device_id: DESKTOP,
        state: DeviceState {
            protocol: PROTOCOL,
            name: "AURA on studio".to_string(),
            published_ms: 0,
            channels: vec![engineering(), design()],
        },
    }]
}

/// Do `command` on the demo's desktops as a desktop would.
pub(crate) fn apply(desktops: &mut [Device], command: &Command) {
    for channel in desktops
        .iter_mut()
        .flat_map(|d| d.state.channels.iter_mut())
    {
        match command {
            Command::Send { channel: id, text } if *id == channel.id => {
                channel.messages.push(message(Author::User, text, 0));
                channel.messages.push(message(
                    Author::Coordinator,
                    "Got it (this is the demo, nothing runs).",
                    0,
                ));
            }
            Command::Approve { request } | Command::Deny { request } => {
                channel.approvals.retain(|a| a.id != *request);
            }
            Command::Stop { channel: id } if *id == channel.id => {
                channel.busy = false;
                channel.streaming.clear();
            }
            _ => {}
        }
    }
}
