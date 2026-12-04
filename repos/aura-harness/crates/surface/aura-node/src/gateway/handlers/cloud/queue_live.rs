//! `WS /v1/queue/live`: the merge queue runner's live feed for its hub
//! (`docs/merge-queue-runner.md`, "Live feed and progress"). Each text
//! frame is one [`LiveEvent`] as JSON: what the feed sent so far first,
//! then each event as it happens. A ping goes out every [`PING_EVERY`]
//! so an idle socket stays open; the hub reconnects when it drops. When
//! the feed ends (its runner stopped or restarted) the socket is closed,
//! so the hub opens the new runner's feed instead of waiting on the old.

use super::*;
use aura_exec_merge_queue::LiveEvent;

/// How often an idle feed pings its hub.
const PING_EVERY: Duration = Duration::from_secs(20);

/// `WS /v1/queue/live`: `409` before the runner starts.
pub(in crate::gateway) async fn queue_live_handler(
    State(state): State<RouterState>,
    ws: WebSocketUpgrade,
) -> Response {
    let runner = match super::queue::runner(&state).await {
        Ok(runner) => runner,
        Err(refused) => return refused.into_response(),
    };
    let events = aura_exec_merge_queue::live::forward(runner.queue().feed());
    ws.on_upgrade(move |socket| async move {
        let (sink, mut stream) = socket.split();
        let mut pumping = tokio::spawn(pump(sink, events));
        // Read until the hub closes, so its close and pongs are answered,
        // or until the pump ends with the feed.
        loop {
            tokio::select! {
                _ = &mut pumping => break,
                message = stream.next() => match message {
                    Some(Ok(WsMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                },
            }
        }
        pumping.abort();
    })
}

/// Send each of `events` into `sink` as a JSON text frame, pinging while
/// none comes, until either side ends; a close frame once the feed ends.
pub(super) async fn pump<S>(mut sink: S, mut events: mpsc::Receiver<LiveEvent>)
where
    S: futures_util::Sink<WsMessage> + Unpin,
{
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    loop {
        let message = tokio::select! {
            event = events.recv() => match event {
                Some(event) => match serde_json::to_string(&event) {
                    Ok(text) => WsMessage::Text(text.into()),
                    Err(error) => {
                        tracing::warn!(%error, "A live queue event could not be written");
                        continue;
                    }
                },
                None => {
                    // The hub may be gone already; the socket ends either way.
                    let _ = sink.send(WsMessage::Close(None)).await;
                    return;
                }
            },
            _ = ping.tick() => WsMessage::Ping(Vec::new().into()),
        };
        if sink.send(message).await.is_err() {
            return;
        }
    }
}
