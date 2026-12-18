use super::*;
use aura_config::BoxdToken;
use axum::{
    body::Bytes,
    http::{HeaderMap, Method, StatusCode},
    routing::any,
    Router,
};
use std::sync::Arc;
use tokio::net::TcpListener;

const TOKEN: &str = "fixture-private-token";
const COMMIT: &str = "1234567890123456789012345678901234567890";
const BRANCH: &str = "aura/private-branch";
const BUNDLE: &[u8] = b"private bundle contents";
const BODY: &str = "private upstream diagnostic";
const ECHO: &str = "private header value";

async fn attempt(app: Router) -> CloudResult<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let node = NodeClient::new("fixture-node", base, BoxdToken::new(TOKEN));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let bundle = HistoryBundle {
        commit: COMMIT.into(),
        upstream: None,
        bytes: BUNDLE.into(),
    };
    let result = upload(&node, bundle, BRANCH).await;
    server.abort();
    result
}

// Assert the full wire transcript, including unexpected/missing requests.
// None represents a GET; Some(n) expects the suffix starting at n.
type Step = (Option<usize>, u16, &'static str);

async fn script(steps: &[Step]) -> CloudResult<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let replies = Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(
        steps.to_vec(),
    )));
    let app = Router::new().route(
        SEED_PATH,
        any(move |method: Method, headers: HeaderMap, body: Bytes| {
            let (_, code, value) = replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or((None, 400, ""));
            tx.send((method, headers, body)).unwrap();
            async move {
                let header = if code == 202 {
                    "x-aura-offset"
                } else {
                    "x-aura-commit"
                };
                (
                    StatusCode::from_u16(code).unwrap(),
                    [(header, value)],
                    if code == 204 { "" } else { BODY },
                )
            }
        }),
    );
    let result = attempt(app).await;
    for &(offset, _, _) in steps {
        let (method, headers, body) = rx.try_recv().unwrap();
        assert_headers(&headers);
        if let Some(n) = offset {
            assert_eq!(method, Method::POST);
            assert_eq!(headers["x-aura-offset"], n.to_string());
            assert_eq!(body.as_ref(), &BUNDLE[n..]);
        } else {
            assert_eq!(method, Method::GET);
            assert!(!headers.contains_key("x-aura-offset"));
            assert!(body.is_empty());
        }
    }
    assert!(rx.try_recv().is_err());
    result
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

const INITIAL: Step = (None, 202, "0");

#[tokio::test]
async fn exact_commit_required_for_both_completion_paths() {
    for receipt in [COMMIT, ECHO, ""] {
        for steps in [
            vec![(None, 204, receipt)],
            vec![INITIAL, (Some(0), 204, receipt)],
        ] {
            let result = script(&steps).await;
            if receipt == COMMIT {
                result.unwrap();
            } else {
                assert!(safe_message(&result.unwrap_err())
                    .contains("did not confirm the requested commit"));
            }
        }
    }
}

#[tokio::test]
async fn status_probe_fails_closed_on_old_or_invalid_node() {
    for step in [
        (None, 405, ECHO),
        (None, 202, ECHO),
        (None, 202, "999"),
        (None, 202, "+0"),
        (None, 202, ""),
    ] {
        safe_message(&script(&[step]).await.unwrap_err());
    }
}

#[tokio::test]
async fn terminal_post_errors_offer_safe_guidance_without_retry() {
    for (status, hint) in [
        (403, "credentials"),
        (408, "timed out"),
        (409, "empty"),
        (413, "size"),
    ] {
        let msg = safe_message(
            &script(&[INITIAL, (Some(0), status, ECHO)])
                .await
                .unwrap_err(),
        );
        assert!(msg.contains(&format!("HTTP {status}")) && msg.contains(hint));
    }
}

#[tokio::test]
async fn retryable_posts_probe_and_resume_the_confirmed_suffix() {
    for status in [400, 502, 503, 504, 423] {
        script(&[
            INITIAL,
            (Some(0), status, ECHO),
            (None, 202, "8"),
            (Some(8), 204, COMMIT),
        ])
        .await
        .unwrap();
    }
}

// No sockets under simulated time: exercise the actual transfer loop with a
// POST that remains pending while the node reports its persisted offset.
async fn simulated(duration: Duration, progressing: bool) -> CloudResult<()> {
    let node = NodeClient::new("fixture-node", "http://unused", BoxdToken::new(TOKEN));
    let start = Instant::now();
    let result = transfer(&node, start, |offset| async move {
        if offset.is_some() {
            sleep(duration).await;
            Ok(Receipt::Done)
        } else {
            let n = usize::try_from(start.elapsed().as_secs()).unwrap();
            Ok(Receipt::Offset(if progressing { n } else { 0 }))
        }
    })
    .await;
    let limit = if progressing { SEED_LIMIT } else { SEED_IDLE };
    assert_eq!(start.elapsed(), duration.min(limit));
    result
}

#[tokio::test(start_paused = true)]
async fn increasing_offset_keeps_slow_post_alive_past_180_seconds() {
    simulated(Duration::from_secs(240), true).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn stalled_post_hits_idle_deadline() {
    let err = simulated(SEED_LIMIT, false).await.unwrap_err();
    assert!(safe_message(&err).contains("upload timed out"));
}

#[tokio::test(start_paused = true)]
async fn continuing_progress_cannot_extend_absolute_cap() {
    let err = simulated(2 * SEED_LIMIT, true).await.unwrap_err();
    assert!(safe_message(&err).contains("upload timed out"));
}

#[tokio::test]
async fn lost_post_response_checks_status_before_sending_more_bytes() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let node = NodeClient::new("fixture-node", base, BoxdToken::new(TOKEN));
    let server = async {
        for (method, response) in [
            ("GET", Some("202 Accepted\r\nx-aura-offset: 0".to_owned())),
            ("POST", None), // Disconnect after headers, with no receipt.
            (
                "GET",
                Some(format!("204 No Content\r\nx-aura-commit: {COMMIT}")),
            ),
        ] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut socket).lines();
            let first = lines.next_line().await.unwrap().unwrap();
            assert_eq!(first, format!("{method} {SEED_PATH} HTTP/1.1"));
            while !lines.next_line().await.unwrap().unwrap().is_empty() {}
            if let Some(response) = response {
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {response}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            }
        }
    };
    let bundle = HistoryBundle {
        commit: COMMIT.into(),
        upstream: None,
        bytes: BUNDLE.into(),
    };
    let ((), result) = tokio::join!(server, upload(&node, bundle, BRANCH));
    result.unwrap();
}

#[tokio::test(start_paused = true)]
async fn retries_and_repeated_offsets_do_not_restart_idle_timer() {
    let node = NodeClient::new("fixture-node", "http://unused", BoxdToken::new(TOKEN));
    let start = Instant::now();
    let err = transfer(&node, start, |offset| async move {
        Ok(if offset.is_some() {
            Receipt::Retry
        } else {
            Receipt::Offset(1)
        })
    })
    .await
    .unwrap_err();
    assert!(safe_message(&err).contains("upload timed out"));
    assert_eq!(start.elapsed(), SEED_IDLE);
}

fn assert_headers(headers: &HeaderMap) {
    assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
    assert_eq!(headers["x-aura-commit"], COMMIT);
    assert_eq!(headers["x-aura-branch"], BRANCH);
    assert_eq!(
        headers["x-aura-digest"],
        blake3::hash(BUNDLE).to_hex().as_str()
    );
    assert_eq!(headers["x-aura-size"], BUNDLE.len().to_string());
}

#[tokio::test(start_paused = true)]
async fn hung_probe_does_not_cancel_a_progressing_post() {
    let node = NodeClient::new("fixture-node", "http://unused", BoxdToken::new(TOKEN));
    let start = Instant::now();
    transfer(&node, start, |offset| async move {
        if offset.is_some() {
            sleep(Duration::from_secs(90)).await;
            return Ok(Receipt::Done);
        }
        match start.elapsed().as_secs() {
            0 => Ok(Receipt::Offset(0)),
            3 => std::future::pending().await,
            seconds => Ok(Receipt::Offset(usize::try_from(seconds).unwrap())),
        }
    })
    .await
    .unwrap();
    assert_eq!(start.elapsed(), Duration::from_secs(90));
}
