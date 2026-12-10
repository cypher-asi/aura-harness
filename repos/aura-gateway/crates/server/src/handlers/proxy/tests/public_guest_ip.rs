//! The public-guest IP limit through the gateway served with connect
//! info, as `main` serves it: a spoofed `X-Forwarded-For` buys no new
//! allowance unless trusted proxy hops are configured, and then only
//! the entry those hops point at is limited.

use super::*;
use aura_gateway_auth::public_rate_limit::PUBLIC_MAX_REQUESTS_PER_WINDOW;
use aura_gateway_auth::TrustedProxies;
use std::net::SocketAddr;

async fn serve_gateway(trusted_proxies: TrustedProxies) -> String {
    let mut state = test_state(
        "guest-ip-secret",
        "http://127.0.0.1:9".to_string(),
        "unused".to_string(),
        None,
        None,
    );
    state.trusted_proxies = trusted_proxies;
    let app = router::create_router().with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .ok();
    });
    format!("http://{addr}/v1/messages")
}

/// A guest request that passes the IP limit stops at the body, which
/// is not JSON, so nothing upstream is called.
async fn guest_status(url: &str, forwarded_for: &str) -> StatusCode {
    let status = reqwest::Client::new()
        .post(url)
        .header("x-forwarded-for", forwarded_for)
        .body("not json")
        .send()
        .await
        .unwrap()
        .status();
    StatusCode::from_u16(status.as_u16()).unwrap()
}

#[tokio::test]
async fn spoofed_forwarded_for_is_ignored_by_default() {
    let url = serve_gateway(TrustedProxies::default()).await;
    for i in 0..PUBLIC_MAX_REQUESTS_PER_WINDOW {
        let spoofed = format!("198.51.100.{i}");
        assert_eq!(guest_status(&url, &spoofed).await, StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        guest_status(&url, "203.0.113.250").await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn trusted_hops_limit_the_client_they_point_at() {
    let url = serve_gateway(TrustedProxies::new(1)).await;
    for i in 0..PUBLIC_MAX_REQUESTS_PER_WINDOW {
        let spoofed = format!("198.51.100.{i}, 203.0.113.7");
        assert_eq!(guest_status(&url, &spoofed).await, StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        guest_status(&url, "192.0.2.1, 203.0.113.7").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        guest_status(&url, "203.0.113.7, 203.0.113.8").await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_guest_without_connect_info_is_refused() {
    let app = router::create_router().with_state(test_state(
        "guest-ip-secret",
        "http://127.0.0.1:9".to_string(),
        "unused".to_string(),
        None,
        None,
    ));
    let req = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("x-forwarded-for", "203.0.113.7")
        .body(Body::from("not json"))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
}
