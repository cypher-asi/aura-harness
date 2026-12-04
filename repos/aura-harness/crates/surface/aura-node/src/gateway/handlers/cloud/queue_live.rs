//! `WS /v1/queue/live`: the merge queue runner's live feed for its hub
//! (`docs/merge-queue-runner.md`, "Live feed and progress"). Each text
//! frame is one [`LiveEvent`] as JSON: what the feed sent so far first,
//! then each event as it happens. A ping goes out every [`PING_EVERY`]
//! so an idle socket stays open; the hub reconnects when it drops.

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
        let pumping = tokio::spawn(pump(sink, events));
        // Read until the hub closes, so its close and pongs are answered.
        while let Some(Ok(message)) = stream.next().await {
            if matches!(message, WsMessage::Close(_)) {
                break;
            }
        }
        pumping.abort();
    })
}

/// Send each of `events` into `sink` as a JSON text frame, pinging while
/// none comes, until either side ends.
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
                None => return,
            },
            _ = ping.tick() => WsMessage::Ping(Vec::new().into()),
        };
        if sink.send(message).await.is_err() {
            return;
        }
    }
}
