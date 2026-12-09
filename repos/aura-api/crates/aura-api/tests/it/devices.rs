//! The device relay's routes: a desktop publishes its state and takes
//! the commands a phone left for it.

use crate::support::{app, call, FakeAccounts, StubGateway, GOOD_TOKEN};
use aura_db::Uuid;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

/// `method uri` with the good token and `body`; the status and the JSON
/// answer (`Null` when there is none).
async fn send(app: &Router, method: &str, uri: &str, body: Vec<u8>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {GOOD_TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// The app with the caller signed in.
async fn signed_in() -> Router {
    let gateway = StubGateway::start().await;
    let app = app(gateway.identity(), Arc::new(FakeAccounts::default()));
    let (status, _, _) = call(&app, "POST", "/v1/sign-in", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    app
}

fn json_body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[tokio::test]
async fn a_published_state_is_listed_until_the_device_is_forgotten() {
    let app = signed_in().await;
    let desk = Uuid::now_v7();
    let state = json!({ "name": "desk", "channels": [] });

    let uri = format!("/v1/devices/{desk}");
    assert_eq!(
        send(&app, "PUT", &uri, json_body(&state)).await.0,
        StatusCode::NO_CONTENT
    );
    let (status, headers, listed) = call(&app, "GET", "/v1/devices", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        listed,
        json!({ "devices": [{ "device_id": desk, "state": state }] })
    );

    assert_eq!(
        send(&app, "DELETE", &uri, Vec::new()).await.0,
        StatusCode::NO_CONTENT
    );
    let (_, _, listed) = call(&app, "GET", "/v1/devices", Some(GOOD_TOKEN)).await;
    assert_eq!(listed, json!({ "devices": [] }));
}

#[tokio::test]
async fn commands_wait_in_id_order_until_taken_and_a_retry_is_not_a_second() {
    let app = signed_in().await;
    let desk = Uuid::now_v7();
    send(&app, "PUT", &format!("/v1/devices/{desk}"), b"{}".to_vec()).await;
    let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
    for (id, text) in [(second, "two"), (first, "one"), (second, "two")] {
        let uri = format!("/v1/devices/{desk}/commands/{id}");
        let body = json_body(&json!({ "send": text }));
        assert_eq!(
            send(&app, "PUT", &uri, body).await.0,
            StatusCode::NO_CONTENT
        );
    }

    let commands = format!("/v1/devices/{desk}/commands");
    let (status, waiting) = send(&app, "GET", &commands, Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        waiting,
        json!({ "commands": [
            { "command_id": first, "command": { "send": "one" } },
            { "command_id": second, "command": { "send": "two" } },
        ] })
    );

    let take = format!("/v1/devices/{desk}/commands/{first}");
    assert_eq!(
        send(&app, "DELETE", &take, Vec::new()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, "DELETE", &take, Vec::new()).await.0,
        StatusCode::NO_CONTENT
    );
    let (_, waiting) = send(&app, "GET", &commands, Vec::new()).await;
    assert_eq!(waiting["commands"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn bad_requests_are_refused_with_their_reason() {
    let app = signed_in().await;
    let desk = Uuid::now_v7();
    let state = format!("/v1/devices/{desk}");
    let cases: [(&str, String, Vec<u8>, StatusCode, &str); 5] = [
        (
            "PUT",
            "/v1/devices/not-a-uuid".into(),
            b"{}".to_vec(),
            StatusCode::BAD_REQUEST,
            "INVALID_REQUEST",
        ),
        (
            "PUT",
            state.clone(),
            b"[1, 2]".to_vec(),
            StatusCode::BAD_REQUEST,
            "INVALID_REQUEST",
        ),
        (
            "PUT",
            state.clone(),
            b"not json".to_vec(),
            StatusCode::BAD_REQUEST,
            "INVALID_REQUEST",
        ),
        (
            "PUT",
            state,
            json_body(&json!({ "big": "x".repeat(600 * 1024) })),
            StatusCode::PAYLOAD_TOO_LARGE,
            "TOO_LARGE",
        ),
        (
            "PUT",
            format!("/v1/devices/{desk}/commands/{}", Uuid::now_v7()),
            b"{}".to_vec(),
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
        ),
    ];
    for (method, uri, body, status, code) in cases {
        let (got, answer) = send(&app, method, &uri, body).await;
        assert_eq!(got, status, "{method} {uri}: {answer}");
        assert_eq!(answer["error"]["code"], code, "{method} {uri}");
    }
}

#[tokio::test]
async fn a_device_that_takes_no_commands_has_a_bounded_queue() {
    let app = signed_in().await;
    let desk = Uuid::now_v7();
    send(&app, "PUT", &format!("/v1/devices/{desk}"), b"{}".to_vec()).await;
    let max = aura_api::devices::MAX_PENDING_COMMANDS;
    let mut last = None;
    for _ in 0..max {
        let id = Uuid::now_v7();
        let uri = format!("/v1/devices/{desk}/commands/{id}");
        assert_eq!(
            send(&app, "PUT", &uri, b"{}".to_vec()).await.0,
            StatusCode::NO_CONTENT
        );
        last = Some(uri);
    }
    let over = format!("/v1/devices/{desk}/commands/{}", Uuid::now_v7());
    let (status, answer) = send(&app, "PUT", &over, b"{}".to_vec()).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer["error"]["code"], "TOO_MANY_COMMANDS");
    let again = last.unwrap();
    assert_eq!(
        send(&app, "PUT", &again, b"{}".to_vec()).await.0,
        StatusCode::NO_CONTENT,
        "a retry of a waiting command still lands"
    );
}

#[tokio::test]
async fn the_relay_needs_a_sign_in_and_an_account() {
    let gateway = StubGateway::start().await;
    let app = app(gateway.identity(), Arc::new(FakeAccounts::default()));
    let (status, _, _) = call(&app, "GET", "/v1/devices", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, body) = call(&app, "GET", "/v1/devices", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no POST /v1/sign-in yet");
    assert_eq!(body["error"]["code"], "NOT_FOUND");
}
