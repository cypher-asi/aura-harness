//! The app against a stub aura-api on `127.0.0.1:0`: a kept sign-in is
//! restored, the shared desktop's channels load, and a message typed on
//! the phone reaches the relay as a command for that desktop.

use aura_mobile::{App, Field, MemoryStore, Options, Screen, Session, SessionStore};
use aura_ui_relay::{Channel, DeviceState, PROTOCOL};
use aura_ui_wgpu::Fonts;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;
use zeroize::Zeroizing;
use zui::{Edges, Size};

const TOKEN: &str = "phone-token";
const DESKTOP: Uuid = Uuid::from_u128(42);

/// Commands the stub was given, as (device, body).
type Received = Arc<Mutex<Vec<(String, Value)>>>;

fn authorized(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {TOKEN}"))
}

fn state() -> DeviceState {
    DeviceState {
        protocol: PROTOCOL,
        name: "AURA on desk".to_string(),
        published_ms: 1,
        channels: vec![Channel {
            id: "c1".to_string(),
            slug: "release".to_string(),
            title: "Release".to_string(),
            ..Channel::default()
        }],
    }
}

async fn devices(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    if !authorized(&headers) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(Json(
        json!({ "devices": [{ "device_id": DESKTOP, "state": state() }] }),
    ))
}

async fn command(
    State(received): State<Received>,
    headers: HeaderMap,
    Path((device, _id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> StatusCode {
    if !authorized(&headers) {
        return StatusCode::UNAUTHORIZED;
    }
    received.lock().unwrap().push((device, body));
    StatusCode::NO_CONTENT
}

async fn stub() -> (String, Received) {
    let received = Received::default();
    let app = Router::new()
        .route("/v1/sign-in", post(|| async { Json(json!({})) }))
        .route("/v1/devices", get(devices))
        .route("/v1/devices/{device}/commands/{id}", put(command))
        .with_state(Arc::clone(&received));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (origin, received)
}

/// Poll `app` until `done` holds, for at most ten seconds.
async fn until(app: &mut App, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(app) {
        assert!(Instant::now() < deadline, "timed out on {:?}", app.screen());
        app.poll();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_sign_in_loads_the_desktop_and_a_message_reaches_it() {
    let (origin, received) = stub().await;
    let store = MemoryStore::default();
    store.save(&Session {
        token: Zeroizing::new(TOKEN.to_string()),
        name: "Ada".to_string(),
    });
    let options = Options {
        api: origin,
        demo: false,
        native_fields: false,
    };
    let mut app = App::new(&options, Box::new(store));
    until(&mut app, |app| *app.screen() == Screen::Channels(DESKTOP)).await;

    let fonts = Fonts::new();
    app.render(Size::new(393.0, 852.0), Edges::default(), &fonts);
    assert!(app.activate("channel:c1"));
    app.set_field(Field::Composer, "hello from the phone");
    assert!(app.activate("send"));
    let wait = Instant::now() + Duration::from_secs(10);
    while received.lock().unwrap().is_empty() {
        assert!(Instant::now() < wait, "no command reached the relay");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (device, body) = received.lock().unwrap()[0].clone();
    assert_eq!(device, DESKTOP.to_string());
    assert_eq!(
        body,
        json!({ "type": "send", "channel": "c1", "text": "hello from the phone" })
    );
}
