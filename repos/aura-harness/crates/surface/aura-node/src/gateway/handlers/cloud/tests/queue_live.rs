//! The runner's live feed socket (`WS /v1/queue/live`): each event goes
//! to the hub as one JSON text frame, in the order the feed sent them,
//! and the pump closes the socket once the feed ends, or ends with it.

use super::super::queue_live::pump;
use aura_exec_merge_queue::{Feed, LiveEvent, LiveKind, Stage};
use axum::extract::ws::Message as WsMessage;
use std::sync::{Arc, Mutex};

/// A sink that keeps what it is sent.
fn kept() -> (
    Arc<Mutex<Vec<WsMessage>>>,
    impl futures_util::Sink<WsMessage, Error = ()> + Unpin,
) {
    let frames = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&frames);
    let sink = futures_util::sink::unfold((), move |(), message: WsMessage| {
        let into = Arc::clone(&into);
        async move {
            into.lock().expect("frames").push(message);
            Ok::<(), ()>(())
        }
    });
    (frames, Box::pin(sink))
}

fn entry() -> aura_exec_merge_queue::MergeEntry {
    let mut state = aura_exec_merge_queue::QueueState::default();
    state.enqueue(
        aura_exec_merge_queue::MergeRequest {
            push: aura_exec_merge_queue::QueuedPush {
                branch: "aura/live".to_string(),
                head: "abc".to_string(),
                remote: None,
            },
            origin: aura_exec_merge_queue::Origin::default(),
        },
        chrono::Utc::now(),
    );
    state.entries.remove(0)
}

#[tokio::test]
async fn each_event_goes_out_as_a_json_frame_in_order_and_the_pump_ends_with_the_feed() {
    let feed = Feed::new();
    feed.begin(&[entry()]);
    feed.stage(Stage::Build, "building");
    let events = aura_exec_merge_queue::live::forward(&feed);
    let (frames, sink) = kept();
    let pumping = tokio::spawn(pump(sink, events));
    feed.line("harness: building", aura_exec_merge_queue::Tone::Plain);
    feed.end(true);
    drop(feed);
    tokio::time::timeout(std::time::Duration::from_secs(5), pumping)
        .await
        .expect("the pump ends with the feed")
        .expect("pump task");
    let kinds: Vec<LiveKind> = frames
        .lock()
        .expect("frames")
        .iter()
        .filter_map(|frame| match frame {
            WsMessage::Text(text) => serde_json::from_str::<LiveEvent>(text).ok(),
            _ => None,
        })
        .map(|event| event.kind)
        .collect();
    assert!(
        matches!(
            kinds.first(),
            Some(LiveKind::Stage {
                stage: Stage::Build,
                ..
            })
        ),
        "what was sent before first: {kinds:?}"
    );
    assert_eq!(kinds.last(), Some(&LiveKind::Ended { passed: true }));
    assert_eq!(kinds.len(), 3);
    let last = frames.lock().expect("frames").last().cloned();
    assert!(
        matches!(last, Some(WsMessage::Close(_))),
        "the socket is closed once the feed ends, so the hub opens the next: {last:?}"
    );
}
