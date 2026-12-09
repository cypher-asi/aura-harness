//! The client against a stub of aura-api's device relay on
//! `127.0.0.1:0`, which keeps what it is sent in memory.

use aura_ui_relay::{Client, Command, DeviceState, RelayError};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const TOKEN: &str = "good";

#[derive(Default)]
struct Relay {
    states: BTreeMap<String, Value>,
    commands: BTreeMap<(String, String), Value>,
}

type Shared = Arc<Mutex<Relay>>;

fn signed_in(headers: &HeaderMap) -> Result<(), StatusCode> {
    let good = format!("Bearer {TOKEN}");
    match headers.get("authorization").and_then(|v| v.to_str().ok()) {
        Some(value) if value == good => Ok(()),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

async fn list(State(relay): State<Shared>, headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    signed_in(&headers)?;
    let relay = relay.lock().unwrap();
    let devices: Vec<Value> = relay
        .states
        .iter()
        .map(|(id, state)| json!({ "device_id": id, "state": state }))
        .collect();
    Ok(Json(json!({ "devices": devices })))
}

async fn publish(
    State(relay): State<Shared>,
    headers: HeaderMap,
    Path(device): Path<String>,
    Json(state): Json<Value>,
) -> Result<StatusCode, StatusCode> {
    signed_in(&headers)?;
    relay.lock().unwrap().states.insert(device, state);
    Ok(StatusCode::NO_CONTENT)
}

async fn commands(
    State(relay): State<Shared>,
    headers: HeaderMap,
    Path(device): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    signed_in(&headers)?;
    let relay = relay.lock().unwrap();
    let commands: Vec<Value> = relay
        .commands
        .iter()
        .filter(|((to, _), _)| *to == device)
        .map(|((_, id), command)| json!({ "command_id": id, "command": command }))
        .collect();
    Ok(Json(json!({ "commands": commands })))
}

async fn put_command(
    State(relay): State<Shared>,
    headers: HeaderMap,
    Path((device, id)): Path<(String, String)>,
    Json(command): Json<Value>,
) -> Result<StatusCode, StatusCode> {
    signed_in(&headers)?;
    relay.lock().unwrap().commands.insert((device, id), command);
    Ok(StatusCode::NO_CONTENT)
}

async fn take(
    State(relay): State<Shared>,
    headers: HeaderMap,
    Path((device, id)): Path<(String, String)>,
) -> Result<StatusCode, StatusCode> {
    signed_in(&headers)?;
    relay.lock().unwrap().commands.remove(&(device, id));
    Ok(StatusCode::NO_CONTENT)
}

async fn stub() -> (Client, Shared) {
    let relay = Shared::default();
    let app = Router::new()
        .route("/v1/devices", get(list))
        .route("/v1/devices/{device}", put(publish))
        .route("/v1/devices/{device}/commands", get(commands))
        .route(
            "/v1/devices/{device}/commands/{id}",
            put(put_command).delete(take),
        )
        .with_state(Arc::clone(&relay));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Client::new(&origin).unwrap(), relay)
}

#[tokio::test]
async fn a_desktop_publishes_and_a_phone_reads_it_and_leaves_commands() {
    let (client, relay) = stub().await;
    let desk = uuid::Uuid::now_v7();
    let state = DeviceState {
        protocol: 1,
        name: "desk".to_string(),
        published_ms: 7,
        channels: Vec::new(),
    };
    client.publish(TOKEN, desk, &state).await.unwrap();
    let devices = client.devices(TOKEN).await.unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!((devices[0].device_id, &devices[0].state), (desk, &state));

    let send = Command::Send {
        channel: "c1".to_string(),
        text: "hello".to_string(),
    };
    let id = client.send(TOKEN, desk, &send).await.unwrap();
    client.resend(TOKEN, desk, id, &send).await.unwrap();
    relay.lock().unwrap().commands.insert(
        (desk.to_string(), uuid::Uuid::now_v7().to_string()),
        json!({ "type": "from_a_newer_phone" }),
    );

    let waiting = client.commands(TOKEN, desk).await.unwrap();
    assert_eq!(waiting.len(), 2, "a resend is one command");
    assert_eq!(
        (waiting[0].command_id, &waiting[0].command),
        (id, &Some(send))
    );
    assert_eq!(waiting[1].command, None, "an unknown kind is read as none");
    for command in &waiting {
        client.take(TOKEN, desk, command.command_id).await.unwrap();
    }
    assert!(client.commands(TOKEN, desk).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_token_is_unauthorized() {
    let (client, _) = stub().await;
    let error = client.devices("bad").await.unwrap_err();
    assert!(matches!(error, RelayError::Unauthorized), "{error}");
}
