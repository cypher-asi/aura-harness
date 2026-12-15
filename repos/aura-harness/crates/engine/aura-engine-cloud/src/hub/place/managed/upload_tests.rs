use super::*;
use aura_config::BoxdToken;
use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode},
    routing::post,
    Router,
};
use tokio::net::TcpListener;

const TOKEN: &str = "fixture-private-token";
const COMMIT: &str = "1234567890123456789012345678901234567890";
const BRANCH: &str = "aura/private-branch";
const BUNDLE: &[u8] = b"private bundle contents";
const BODY: &str = "private upstream diagnostic";
const ECHO: &str = "private header value";

async fn attempt(app: Router, timeout: Duration) -> CloudResult<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let node = NodeClient::new("fixture-node", base, BoxdToken::new(TOKEN));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let bundle = HistoryBundle {
        commit: COMMIT.into(),
        upstream: None,
        bytes: BUNDLE.into(),
    };
    let result = upload(&node, bundle, BRANCH, timeout).await;
    server.abort();
    result
}

fn endpoint(status: StatusCode, receipt: &'static str) -> Router {
    Router::new().route(
        "/v1/workspace/seed",
        post(move |headers: HeaderMap, body: Bytes| async move {
            let value = |key: &str| headers.get(key).and_then(|v| v.to_str().ok());
            let bearer = format!("Bearer {TOKEN}");
            let valid = value("authorization") == Some(bearer.as_str())
                && value("x-aura-commit") == Some(COMMIT)
                && value("x-aura-branch") == Some(BRANCH)
                && body.as_ref() == BUNDLE;
            let status = if valid {
                status
            } else {
                StatusCode::BAD_REQUEST
            };
            (
                status,
                [("x-aura-commit", receipt)],
                if status == StatusCode::NO_CONTENT {
                    ""
                } else {
                    BODY
                },
            )
        }),
    )
}

fn safe_message(err: &CloudError) -> String {
    let message = err.to_string();
    for private in [
        TOKEN,
        BRANCH,
        COMMIT,
        "private bundle",
        BODY,
        ECHO,
        "127.0.0.1",
    ] {
        assert!(!message.contains(private));
    }
    message
}

#[tokio::test]
async fn authenticated_upload_requires_confirmation_of_the_exact_commit() {
    let timeout = Duration::from_secs(5);
    attempt(endpoint(StatusCode::NO_CONTENT, COMMIT), timeout)
        .await
        .unwrap();
    let mismatch = attempt(endpoint(StatusCode::NO_CONTENT, ECHO), timeout)
        .await
        .unwrap_err();
    assert!(safe_message(&mismatch).contains("did not confirm the requested commit"));
    let missing = Router::new().route(
        "/v1/workspace/seed",
        post(|| async { StatusCode::NO_CONTENT }),
    );
    let err = attempt(missing, timeout).await.unwrap_err();
    assert!(safe_message(&err).contains("did not confirm the requested commit"));
}

#[tokio::test]
async fn status_errors_offer_guidance_without_echoing_node_data() {
    for (status, hint) in [
        (StatusCode::FORBIDDEN, "credentials"),
        (StatusCode::CONFLICT, "empty"),
        (StatusCode::PAYLOAD_TOO_LARGE, "size"),
    ] {
        let err = attempt(endpoint(status, ECHO), Duration::from_secs(5))
            .await
            .unwrap_err();
        let message = safe_message(&err);
        assert!(message.contains(&format!("HTTP {}", status.as_u16())) && message.contains(hint));
    }
}

#[tokio::test]
async fn stalled_upload_reports_a_safe_timeout() {
    let stalled = Router::new().route(
        "/v1/workspace/seed",
        post(std::future::pending::<StatusCode>),
    );
    let err = attempt(stalled, Duration::from_millis(100))
        .await
        .unwrap_err();
    assert!(safe_message(&err).contains("upload timed out"));
}
