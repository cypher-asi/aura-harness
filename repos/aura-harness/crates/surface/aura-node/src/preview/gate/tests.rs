//! The gate against a local test app, with no sleeps: access, the
//! cookie trade, what is rewritten each way, and an upgrade spliced
//! through.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::http::HeaderMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

/// A test app: answers each request with what it got, as JSON, and
/// counts them; `/away` redirects to its own `localhost` address.
async fn app() -> (u16, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let counted = Arc::clone(&hits);
    let router = axum::Router::new().fallback(move |request: Request<Body>| {
        let counted = Arc::clone(&counted);
        async move {
            counted.fetch_add(1, Ordering::SeqCst);
            if request.uri().path() == "/away" {
                let location = format!("http://localhost:{port}/next");
                return (StatusCode::FOUND, [(header::LOCATION, location)]).into_response();
            }
            let headers: serde_json::Map<String, serde_json::Value> = request
                .headers()
                .iter()
                .map(|(name, value)| {
                    (
                        name.to_string(),
                        value.to_str().unwrap_or_default().to_string().into(),
                    )
                })
                .collect();
            axum::Json(serde_json::json!({
                "uri": request.uri().to_string(),
                "headers": headers,
            }))
            .into_response()
        }
    });
    tokio::spawn(async move { axum::serve(listener, router).await });
    (port, hits)
}

/// A gate for `app_port` opening with a fresh token: its port and token.
async fn gate(app_port: u16) -> (u16, PreviewToken) {
    let token = PreviewToken::generate();
    let config = Arc::new(GateConfig::new(
        PreviewLabel::parse("web").unwrap(),
        &token,
        app_port,
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(listener, config));
    (port, token)
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

async fn seen(response: reqwest::Response) -> (serde_json::Value, HeaderMap) {
    assert_eq!(response.status(), 200);
    let headers = response.headers().clone();
    (response.json().await.unwrap(), headers)
}

#[tokio::test]
async fn no_token_or_the_wrong_one_is_refused_before_the_app() {
    let (app_port, hits) = app().await;
    let (port, _token) = gate(app_port).await;
    let base = format!("http://127.0.0.1:{port}");
    let wrong = PreviewToken::generate();
    let tries = [
        client().get(&base).send().await.unwrap(),
        client()
            .get(format!("{base}/?aura_preview={}", wrong.expose()))
            .send()
            .await
            .unwrap(),
        client()
            .get(&base)
            .header(header::COOKIE, format!("aura_preview={}", wrong.expose()))
            .send()
            .await
            .unwrap(),
        client()
            .get(&base)
            .bearer_auth("nope")
            .send()
            .await
            .unwrap(),
    ];
    for response in tries {
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(
            !response.headers().contains_key(header::WWW_AUTHENTICATE),
            "no browser login prompt, ever"
        );
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0, "the app is never contacted");
}

#[tokio::test]
async fn a_query_token_is_traded_for_a_cookie_and_a_clean_address() {
    let (app_port, hits) = app().await;
    let (port, token) = gate(app_port).await;
    let url = format!(
        "http://127.0.0.1:{port}/docs?page=2&aura_preview={}",
        token.expose()
    );
    let response = client().get(url).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/docs?page=2");
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with(&format!("aura_preview={};", token.expose())));
    for flag in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=2592000",
    ] {
        assert!(cookie.contains(flag), "{cookie}");
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_cookie_and_the_bearer_pass_and_the_app_never_sees_them() {
    let (app_port, _hits) = app().await;
    let (port, token) = gate(app_port).await;
    let base = format!("http://127.0.0.1:{port}");
    let (body, _) = seen(
        client()
            .get(format!("{base}/x?q=1"))
            .header(header::HOST, "web-aura-ab.boxd.sh")
            .header(header::ORIGIN, "https://web-aura-ab.boxd.sh")
            .header(
                header::COOKIE,
                format!("theme=dark; aura_preview={}", token.expose()),
            )
            .send()
            .await
            .unwrap(),
    )
    .await;
    let headers = &body["headers"];
    assert_eq!(body["uri"], "/x?q=1");
    assert_eq!(headers["cookie"], "theme=dark");
    assert_eq!(headers["host"], format!("localhost:{app_port}"));
    assert_eq!(headers["origin"], format!("http://localhost:{app_port}"));
    assert_eq!(headers["x-forwarded-host"], "web-aura-ab.boxd.sh");
    assert_eq!(headers["x-forwarded-proto"], "https");

    let (body, _) = seen(
        client()
            .get(&base)
            .bearer_auth(token.expose())
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert!(body["headers"].get("authorization").is_none());
    assert!(body["headers"].get("cookie").is_none());
}

#[tokio::test]
async fn a_redirect_to_localhost_points_back_at_the_public_address() {
    let (app_port, _hits) = app().await;
    let (port, token) = gate(app_port).await;
    let response = client()
        .get(format!("http://127.0.0.1:{port}/away"))
        .header(header::HOST, "web-aura-ab.boxd.sh")
        .header("x-aura-preview", token.expose())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(
        response.headers()[header::LOCATION],
        "https://web-aura-ab.boxd.sh/next"
    );
}

/// An app that switches protocols on any request, then echoes.
async fn echo_app() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            socket.read_exact(&mut byte).await.unwrap();
            head.push(byte[0]);
        }
        socket
            .write_all(
                b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: echo\r\n\r\n",
            )
            .await
            .unwrap();
        let mut buffer = [0u8; 64];
        let read = socket.read(&mut buffer).await.unwrap();
        socket.write_all(&buffer[..read]).await.unwrap();
    });
    port
}

#[tokio::test]
async fn an_upgrade_with_the_cookie_is_spliced_through() {
    let (port, token) = gate(echo_app().await).await;
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!(
        "GET /hmr HTTP/1.1\r\nHost: web-aura-ab.boxd.sh\r\nConnection: Upgrade\r\n\
         Upgrade: echo\r\nCookie: aura_preview={}\r\n\r\n",
        token.expose()
    );
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        socket.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    assert!(String::from_utf8_lossy(&head).starts_with("HTTP/1.1 101"));
    socket.write_all(b"ping").await.unwrap();
    let mut echoed = [0u8; 4];
    socket.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"ping");
}

#[test]
fn the_query_token_is_found_and_taken_out() {
    assert_eq!(auth::query_token(Some("a=1&aura_preview=abc")), Some("abc"));
    assert_eq!(auth::query_token(Some("aura_previewx=abc")), None);
    assert_eq!(
        auth::strip_query_token(Some("a=1&aura_preview=abc&b=2")),
        Some("a=1&b=2".to_string())
    );
    assert_eq!(auth::strip_query_token(Some("aura_preview=abc")), None);
}
