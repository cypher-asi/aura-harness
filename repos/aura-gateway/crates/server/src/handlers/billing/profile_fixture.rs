//! Bridge the separate Cargo workspaces without a runtime dependency. Only local
//! listeners, fixture JWTs, and an in-memory provider are involved.
use super::{gateway, test_jwt, HeaderMap, Json, Router, StatusCode, TcpListener, SECRET};
use axum::body::Bytes;
use axum::http::{Method, Uri};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Provider {
    calls: [usize; 3], // checkout, portal, cancel (Alice only)
}

impl Provider {
    fn respond(&mut self, alice: bool, method: Method, uri: Uri, body: Bytes) -> Option<Value> {
        let balance = if alice { 110 } else { 220 };
        let plan = if alice && self.calls[0] > self.calls[2] {
            "sage"
        } else {
            "mortal"
        };
        Some(match (method, uri.path()) {
            (Method::GET, "/v1/accounts/me") => json!({"balance_cents": balance}),
            (Method::GET, "/v1/subscriptions/me") => {
                json!({"plan":plan, "is_subscribed":plan == "sage"})
            }
            (Method::GET, "/v1/credits/transactions") => {
                json!({"transactions":[{"id":"grant", "transaction_type":"bonus", "amount_cents":balance}]})
            }
            (Method::GET, "/v1/payments") => json!({"payments":[]}),
            (Method::POST, "/v1/subscriptions/checkout")
                if alice
                    && serde_json::from_slice::<Value>(&body).ok()? == json!({"plan":"sage"}) =>
            {
                self.calls[0] += 1;
                json!({"url":"https://checkout.stripe.com/c/pay/fixture"})
            }
            (Method::POST, "/v1/subscriptions/portal") if alice => {
                self.calls[1] += 1;
                json!({"url":"https://billing.stripe.com/p/session/fixture"})
            }
            (Method::POST, "/api/subscriptions/cancel") if alice => {
                self.calls[2] += 1;
                json!({"cancelled":true})
            }
            _ => return None,
        })
    }
}

async fn listen(router: Router) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    port
}

#[tokio::test]
#[ignore = "requires the companion aura-app unit-test executable; see docs/billing.md"]
async fn desktop_gateway_provider() {
    let state = Arc::new(Mutex::new(Provider::default()));
    let provider = state.clone();
    let tokens = [
        test_jwt(SECRET, "fixture-alice"),
        test_jwt(SECRET, "fixture-bob"),
    ];
    let bearers = tokens.clone().map(|t| format!("Bearer {t}"));
    let stub = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let caller = headers
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .and_then(|h| bearers.iter().position(|b| b == h));
            let result =
                caller.and_then(|i| provider.lock().unwrap().respond(i == 0, method, uri, body));
            async move { result.map(Json).ok_or(StatusCode::UNAUTHORIZED) }
        },
    );
    let upstream = listen(stub).await;
    let port = listen(gateway(format!("http://127.0.0.1:{upstream}"))).await;
    let mut child = tokio::process::Command::new(
        std::env::var_os("PROFILE_TEST_BIN").expect("set PROFILE_TEST_BIN"),
    );
    child
        .args(["--ignored", "profile_fixture_client"])
        .env_clear()
        .env("NO_PROXY", "*")
        .env("FIXTURE_PORT", port.to_string())
        .env("FIXTURE_ALICE", &tokens[0])
        .env("FIXTURE_BOB", &tokens[1])
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(30), child.output())
        .await
        .unwrap()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && report.contains("1 passed;"),
        "{report}"
    );
    assert_eq!(state.lock().unwrap().calls, [1, 1, 1]);
}
