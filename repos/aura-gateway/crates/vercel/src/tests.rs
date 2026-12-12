use super::*;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::routing::get;
use http_body_util::Full;
use tokio::task::JoinHandle;

/// A spawner that runs tasks on Tokio and keeps their handles, so a test
/// can wait for every one of them.
#[derive(Clone, Default)]
struct Recorded(Arc<Mutex<Vec<JoinHandle<()>>>>);

impl Recorded {
    fn spawner(&self) -> Spawner {
        let handles = Arc::clone(&self.0);
        Spawner::new(move |task| handles.lock().unwrap().push(tokio::spawn(task)))
    }

    fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// Wait for every task, including those started while waiting.
    async fn finish(&self) {
        loop {
            let pending: Vec<_> = self.0.lock().unwrap().drain(..).collect();
            if pending.is_empty() {
                return;
            }
            for handle in pending {
                handle.await.unwrap();
            }
        }
    }
}

fn empty_get(path: &str) -> Request<Full<Bytes>> {
    Request::get(path).body(Full::new(Bytes::new())).unwrap()
}

async fn text(response: Response<ResponseBody>) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn a_request_reaches_its_route_by_its_original_path() {
    let router = Router::new().route("/health", get(|| async { "ok" }));
    let recorded = Recorded::default();
    let response = serve(router, recorded.spawner(), empty_get("/health")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(text(response).await, "ok");
    recorded.finish().await;
}

#[tokio::test]
async fn an_unknown_path_is_the_router_s_404() {
    let router = Router::new().route("/health", get(|| async { "ok" }));
    let request = empty_get("/api/aura-gateway-vercel/nothing");
    let response = serve(router, Recorded::default().spawner(), request).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_client_address_is_the_one_vercel_reports() {
    let router = Router::new().route(
        "/who",
        get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move { peer.ip().to_string() }),
    );
    let cases = [
        (Some("203.0.113.7"), "203.0.113.7"),
        (Some(" 2001:db8::1 "), "2001:db8::1"),
        (Some("not an address"), "127.0.0.1"),
        (None, "127.0.0.1"),
    ];
    for (header, expected) in cases {
        let mut request = empty_get("/who");
        if let Some(value) = header {
            request
                .headers_mut()
                .insert(CLIENT_IP_HEADER, value.parse().unwrap());
        }
        let response = serve(router.clone(), Recorded::default().spawner(), request).await;
        assert_eq!(text(response).await, expected, "{header:?}");
    }
}

#[tokio::test]
async fn work_a_handler_starts_is_handed_to_the_runtime() {
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let done_tx = Arc::new(Mutex::new(Some(done_tx)));
    let router = Router::new().route(
        "/bill",
        get(move || {
            let done_tx = Arc::clone(&done_tx);
            async move {
                background::spawn(async move {
                    if let Some(tx) = done_tx.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                });
                "charged"
            }
        }),
    );
    let recorded = Recorded::default();
    let response = serve(router, recorded.spawner(), empty_get("/bill")).await;
    assert_eq!(text(response).await, "charged");
    recorded.finish().await;
    done_rx.await.unwrap();
    // The debit and the pump that sent the answer.
    assert_eq!(recorded.count(), 0, "finish drained them");
}

#[tokio::test]
async fn a_streamed_answer_arrives_frame_by_frame() {
    let (chunks_tx, chunks_rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(4);
    let chunks_rx = Arc::new(Mutex::new(Some(chunks_rx)));
    let router = Router::new().route(
        "/events",
        get(move || {
            let rx = chunks_rx.lock().unwrap().take().unwrap();
            async move { Body::from_stream(ReceiverStream::new(rx)) }
        }),
    );
    let recorded = Recorded::default();
    let response = serve(router, recorded.spawner(), empty_get("/events")).await;
    let mut body = response.into_body();

    chunks_tx.send(Ok(Bytes::from("data: one\n\n"))).await.unwrap();
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert_eq!(first, "data: one\n\n");

    chunks_tx.send(Ok(Bytes::from("data: two\n\n"))).await.unwrap();
    drop(chunks_tx);
    let rest = body.collect().await.unwrap().to_bytes();
    assert_eq!(rest, "data: two\n\n");
    recorded.finish().await;
}

#[tokio::test]
async fn a_client_that_goes_away_stops_the_pump() {
    let router = Router::new().route(
        "/endless",
        get(|| async {
            let frames = tokio_stream::iter(std::iter::repeat_with(|| {
                Ok::<_, std::io::Error>(Bytes::from_static(b"data: tick\n\n"))
            }));
            Body::from_stream(frames)
        }),
    );
    let recorded = Recorded::default();
    let response = serve(router, recorded.spawner(), empty_get("/endless")).await;
    drop(response);
    // Ends only because the pump stops once nobody reads.
    recorded.finish().await;
}
