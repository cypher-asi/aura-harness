//! The hub's door on its own, in front of a stand-in session: nothing a
//! client sends starts a process on the hub. A driving client that writes
//! a typed command or a terminal request into a frame by hand gets neither
//! to the session, while its next ordinary event does.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use async_trait::async_trait;
use aura_app::hub_serve::{Door, Doorman};
use aura_ui::events::TerminalRequest;
use aura_ui::UiEvent;
use aura_ui_wire::{decode, encode, ClientFrame, HubFrame, WIRE_PATH, WIRE_VERSION};
use futures_util::{SinkExt as _, StreamExt as _};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// Lets everyone in: the test is about what comes in after.
struct Anyone;

#[async_trait]
impl Doorman for Anyone {
    async fn admit(&self, _token: &str) -> Result<(), String> {
        Ok(())
    }
}

/// A door on a loopback port, and what reaches its session.
async fn open_door() -> (String, mpsc::Receiver<UiEvent>) {
    let (events, session) = mpsc::channel(16);
    let door = Door::new(events, Arc::new(Anyone));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}{WIRE_PATH}", listener.local_addr().unwrap());
    let router = door.router();
    tokio::spawn(async move { axum::serve(listener, router).await });
    (url, session)
}

/// A frame carrying `event`, written as a client could write it by hand:
/// the wire's own encoder refuses these.
fn hand_written(event: &UiEvent) -> Message {
    let body = serde_json::to_value(event).unwrap();
    Message::Text(
        serde_json::json!({ "kind": "event", "event": body })
            .to_string()
            .into(),
    )
}

#[tokio::test]
async fn a_typed_command_or_a_terminal_never_reaches_the_hubs_session() {
    let (url, mut session) = open_door().await;
    let (mut socket, _) = tokio_tungstenite::connect_async(url.as_str())
        .await
        .unwrap();
    let hello = ClientFrame::Hello {
        wire: WIRE_VERSION,
        token: "t".into(),
        client: "attacker".into(),
        drive: true,
        last_seq: None,
    };
    socket
        .send(Message::Text(encode(&hello).unwrap().into()))
        .await
        .unwrap();
    let welcome = socket.next().await.unwrap().unwrap();
    let welcome: HubFrame = decode(welcome.to_text().unwrap()).unwrap();
    assert!(
        matches!(welcome, HubFrame::Welcome { driver: true, .. }),
        "{welcome:?}"
    );

    let run = UiEvent::RunCommand {
        agent_id: "ab12".into(),
        command: "touch /tmp/owned".into(),
        cols: 80,
    };
    let terminal = UiEvent::Terminal(TerminalRequest::Open {
        agent_id: "ab12".into(),
        cols: 80,
        rows: 24,
    });
    socket.send(hand_written(&run)).await.unwrap();
    socket.send(hand_written(&terminal)).await.unwrap();
    // Frames are taken in order: once this arrives, the two before it
    // were handled.
    let after = ClientFrame::Event {
        event: UiEvent::RefreshAgents,
    };
    socket
        .send(Message::Text(encode(&after).unwrap().into()))
        .await
        .unwrap();

    let first = tokio::time::timeout(Duration::from_secs(10), session.recv())
        .await
        .expect("the ordinary event arrives")
        .expect("the door is open");
    assert!(matches!(first, UiEvent::RefreshAgents), "{first:?} got in");
    assert!(session.try_recv().is_err(), "something else got in");
}
