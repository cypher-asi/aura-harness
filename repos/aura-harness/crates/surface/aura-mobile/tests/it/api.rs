//! A stub of aura-api's device relay on `127.0.0.1:0`, keyed by zID
//! identity as aura-api is: each bearer is checked against the stub zauth
//! (`Zauth::identity_of`), desktops are listed only to their own identity,
//! and a command reaches only a desktop of the caller's.

use crate::zauth::Zauth;
use aura_ui_relay::{Channel, DeviceState, PROTOCOL};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// A command the relay took: who sent it, for which desktop, and what.
#[derive(Debug, Clone, PartialEq)]
pub struct Received {
    pub identity: String,
    pub device: Uuid,
    pub body: Value,
}

#[derive(Default)]
struct Relay {
    /// device -> (owner identity, state)
    devices: HashMap<Uuid, (String, Value)>,
    received: Vec<Received>,
    /// Calls refused for a token zauth doesn't stand behind
    refused: usize,
}

#[derive(Clone)]
struct Shared {
    zauth: Zauth,
    relay: Arc<Mutex<Relay>>,
}

impl Shared {
    fn identity(&self, headers: &HeaderMap) -> Result<String, StatusCode> {
        let bearer = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or_default();
        self.zauth.identity_of(bearer).ok_or_else(|| {
            self.relay.lock().unwrap().refused += 1;
            StatusCode::UNAUTHORIZED
        })
    }
}

/// The running stub.
#[derive(Clone)]
pub struct Api {
    pub origin: String,
    relay: Arc<Mutex<Relay>>,
}

impl Api {
    pub async fn start(zauth: &Zauth) -> Self {
        let relay = Arc::new(Mutex::new(Relay::default()));
        let shared = Shared {
            zauth: zauth.clone(),
            relay: Arc::clone(&relay),
        };
        let app = Router::new()
            .route("/v1/sign-in", post(sign_in))
            .route("/v1/devices", get(devices))
            .route("/v1/devices/{device}", put(publish))
            .route("/v1/devices/{device}/commands/{id}", put(command))
            .with_state(shared);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { origin, relay }
    }

    pub fn received(&self) -> Vec<Received> {
        self.relay.lock().unwrap().received.clone()
    }

    pub fn refused(&self) -> usize {
        self.relay.lock().unwrap().refused
    }
}

/// A desktop's state with one channel, `c1`.
pub fn desktop(name: &str) -> DeviceState {
    DeviceState {
        protocol: PROTOCOL,
        name: name.to_string(),
        published_ms: 1,
        channels: vec![Channel {
            id: "c1".to_string(),
            slug: "release".to_string(),
            title: "Release".to_string(),
            ..Channel::default()
        }],
    }
}

async fn sign_in(
    State(shared): State<Shared>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    let identity = shared.identity(&headers)?;
    Ok(Json(json!({ "user_id": identity })))
}

async fn devices(
    State(shared): State<Shared>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    let identity = shared.identity(&headers)?;
    let relay = shared.relay.lock().unwrap();
    let mine: Vec<Value> = relay
        .devices
        .iter()
        .filter(|(_, (owner, _))| *owner == identity)
        .map(|(id, (_, state))| json!({ "device_id": id, "state": state }))
        .collect();
    Ok(Json(json!({ "devices": mine })))
}

async fn publish(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(device): Path<Uuid>,
    Json(state): Json<Value>,
) -> StatusCode {
    let Ok(identity) = shared.identity(&headers) else {
        return StatusCode::UNAUTHORIZED;
    };
    let mut relay = shared.relay.lock().unwrap();
    relay.devices.insert(device, (identity, state));
    StatusCode::NO_CONTENT
}

async fn command(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path((device, _id)): Path<(Uuid, String)>,
    Json(body): Json<Value>,
) -> StatusCode {
    let Ok(identity) = shared.identity(&headers) else {
        return StatusCode::UNAUTHORIZED;
    };
    let mut relay = shared.relay.lock().unwrap();
    if relay.devices.get(&device).map(|(owner, _)| owner) != Some(&identity) {
        return StatusCode::NOT_FOUND;
    }
    relay.received.push(Received {
        identity,
        device,
        body,
    });
    StatusCode::NO_CONTENT
}
