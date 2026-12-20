//! A missing placement mark must not make restart recovery wait behind
//! the original turn. Exercise HTTP conflict, websocket replay and live
//! output together, and verify that no second prompt reaches the node.

use super::*;
use crate::hub::follow::StreamEnd;
use crate::hub::node_client::NodeClient;
use crate::hub::turn::TurnPrompt;
use aura_config::BoxdToken;
use aura_core_protocol::{AssistantMessageEnd, ProgressMsg, PROGRESS_REPLAYED};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, Mutex};

struct Node {
    client: NodeClient,
    output: mpsc::Sender<OutboundMessage>,
    input: mpsc::Receiver<String>,
    requests: Arc<AtomicUsize>,
}

use axum::http::StatusCode;

async fn serve() -> Node {
    serve_status(StatusCode::OK, r#"{"status":"chat_active"}"#).await
}

async fn serve_status(code: StatusCode, body: &'static str) -> Node {
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&requests);

    let (output, rx) = mpsc::channel(32);
    let rx = Arc::new(Mutex::new(Some(rx)));
    let (input, received) = mpsc::channel(32);
    let router = Router::new()
        .route(
            "/v1/run",
            post(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                async {
                    (
                        axum::http::StatusCode::CONFLICT,
                        Json(serde_json::json!({"code":"agent_busy","run_id":"survived"})),
                    )
                }
            }),
        )
        .route(
            "/v1/run/survived/status",
            get(move || async move { (code, body) }),
        )
        .route(
            "/agents/{agent}/record",
            get(|| async { Json(Vec::<serde_json::Value>::new()) }),
        )
        .route(
            "/stream/survived",
            get(move |ws: WebSocketUpgrade| {
                let rx = Arc::clone(&rx);
                let input = input.clone();
                async move {
                    ws.on_upgrade(move |socket| async move {
                        stream(socket, rx.lock().await.take().expect("one stream"), input).await;
                    })
                }
            }),
        );
    let router = count_stops(router, Arc::clone(&requests));
    let base = bind(router).await;
    Node {
        client: NodeClient::new("test-node", base, BoxdToken::new("test-token-0123456")),
        output,
        input: received,
        requests,
    }
}

fn count_stops(router: Router, stops: Arc<AtomicUsize>) -> Router {
    router.route(
        "/v1/run/survived/stop",
        post(move || async move {
            stops.fetch_add(1, Ordering::SeqCst);
            StatusCode::OK
        }),
    )
}

async fn bind(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    base
}

async fn stream(
    mut socket: WebSocket,
    mut output: mpsc::Receiver<OutboundMessage>,
    input: mpsc::Sender<String>,
) {
    loop {
        tokio::select! {
            Some(event) = output.recv() => {
                if socket.send(Message::Text(serde_json::to_string(&event).unwrap().into())).await.is_err() { break; }
            }
            frame = socket.recv() => match frame {
                Some(Ok(Message::Text(text))) => { let _ = input.send(text.to_string()).await; }
                _ => break,
            }
        }
    }
}

fn replayed() -> OutboundMessage {
    OutboundMessage::Progress(ProgressMsg {
        stage: PROGRESS_REPLAYED.into(),
        tool_name: None,
        elapsed_ms: None,
        message: None,
        reset_text_bytes: None,
        reset_thinking_bytes: None,
    })
}

async fn until_output(events: &mut mpsc::Receiver<RemoteEvent>) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(event) = events.recv().await {
            if matches!(event, RemoteEvent::ToolOutput { .. }) {
                return;
            }
            assert!(
                !matches!(event, RemoteEvent::Done(_) | RemoteEvent::Failed(_)),
                "{event:?}"
            );
        }
        panic!("closed without live output");
    })
    .await
    .expect("live output before the turn ends");
}

#[tokio::test]
async fn restart_adopts_a_surviving_turn_without_sending_a_second_prompt() {
    let (hub, fake, dir) = hub();
    let mut node = serve().await;
    let agent = AgentId::generate();
    adopt_machine_at(&hub, &fake, (agent, dir.path(), None), node.client.base()).await;
    assert!(
        hub.unfinished_turns().is_empty(),
        "lost mark reproduces the restart"
    );
    let turn = TurnPrompt::new(
        agent,
        TurnAsk {
            resume_existing: true,
            prompt: "carry on".into(),
            ..TurnAsk::default()
        },
    );
    let (tx, mut events) = mpsc::channel(32);
    let driven = Arc::clone(&hub);
    let client = node.client.clone();
    let task = tokio::spawn(async move {
        driven
            .drive_turn(&client, &turn, &tx, &CancellationToken::new())
            .await
    });
    node.show_work().await;
    until_output(&mut events).await;
    assert!(
        hub.turn_marked(&agent.to_hex()),
        "recovery is durable before showing progress"
    );
    assert!(!task.is_finished(), "output arrives while work runs");
    node.finish().await;
    let (run, end) = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.as_deref(), Some("survived"));
    assert!(matches!(end, StreamEnd::Seen(Ok(()))));
    assert_eq!(node.requests.load(Ordering::SeqCst), 1);
    assert!(
        node.input.try_recv().is_err(),
        "no duplicate prompt or steering was sent"
    );
}

#[tokio::test]
async fn ordinary_queued_work_shows_the_running_turn_without_completing_early() {
    let node = serve().await;
    let (tx, mut events) = mpsc::channel(32);
    let client = node.client.clone();
    let cancel = CancellationToken::new();
    let stopped = cancel.clone();
    let request = super::super::request::chat_request(AgentId::generate(), &TurnAsk::default());
    let task = tokio::spawn(async move {
        super::super::busy::start_when_free(&client, &request, &tx, &stopped, false).await
    });
    node.output
        .send(OutboundMessage::ToolUseStart(ToolUseStart {
            id: "t1".into(),
            name: "run_command".into(),
        }))
        .await
        .unwrap();
    let status = tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(event) = events.recv().await {
            match event {
                RemoteEvent::Status(status) if status.contains("running run_command") => {
                    return status
                }
                RemoteEvent::Status(_) => {}
                other => {
                    panic!("the queued turn must not receive another turn's result: {other:?}")
                }
            }
        }
        panic!("no progress shown");
    })
    .await
    .unwrap();
    assert!(status.starts_with(WAITING));
    cancel.cancel();
    assert!(task.await.unwrap().is_err());
}

impl Node {
    async fn show_work(&self) {
        self.output.send(replayed()).await.unwrap();
        self.output
            .send(OutboundMessage::ToolUseStart(ToolUseStart {
                id: "t1".into(),
                name: "run_command".into(),
            }))
            .await
            .unwrap();
        self.output
            .send(OutboundMessage::ToolOutput(ToolOutputMsg {
                id: "t1".into(),
                chunk: "building now".into(),
            }))
            .await
            .unwrap();
    }

    async fn finish(&self) {
        self.output
            .send(OutboundMessage::AssistantMessageEnd(Box::new(
                AssistantMessageEnd {
                    message_id: "reply".into(),
                    stop_reason: "end_turn".into(),
                    usage: Default::default(),
                    files_changed: Default::default(),
                    originating_user_id: None,
                },
            )))
            .await
            .unwrap();
    }
}

async fn quiet_run(mut node: Node, head: u64, expected: Option<&str>) -> StreamEnd {
    use crate::hub::follow::{RunWatch, Shown};
    use aura_core_types::{RecordEntry, Transaction, TransactionType};
    let (hub, _fake, _dir) = hub();
    let agent = AgentId::generate();
    let reply = Transaction::new_chained(agent, TransactionType::AgentMsg, b"reply".to_vec(), None);
    test_support::store(&hub)
        .append_entry_direct(agent, 1, &RecordEntry::builder(1, reply).build())
        .unwrap();
    let socket = turn::connect_run(&node.client, "survived").await.unwrap();
    let watch = RunWatch {
        hub: &hub,
        agent,
        node: &node.client,
        run_id: "survived",
        head,
    };
    let (_send, mut input) = mpsc::unbounded_channel();
    let (tx, mut events) = mpsc::channel(32);
    let cancel = CancellationToken::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(600);
    let follow = watch.follow(
        Some(socket),
        &mut input,
        Shown::Live,
        &tx,
        &cancel,
        deadline,
    );
    tokio::pin!(follow);
    tokio::time::pause();
    assert!(futures_util::poll!(&mut follow).is_pending());
    tokio::time::advance(Duration::from_secs(35)).await;
    tokio::time::resume();
    let end = tokio::time::timeout(Duration::from_secs(5), async {
        if let Some(expected) = expected {
            tokio::select! {
                _ = &mut follow => panic!("ended without confirmation"),
                event = events.recv() => assert!(matches!(event, Some(RemoteEvent::Status(s)) if s.contains(expected))),
            }
            node.finish().await;
        }
        follow.await
    }).await.unwrap();
    assert_eq!(node.requests.load(Ordering::SeqCst), 0);
    assert!(node.input.try_recv().is_err());
    end
}

#[tokio::test]
async fn missing_run_with_open_stream_requires_a_new_reply() {
    let node = serve_status(
        StatusCode::NOT_FOUND,
        r#"{"error":"run survived not found"}"#,
    )
    .await;
    assert!(matches!(
        quiet_run(node, 0, None).await,
        StreamEnd::Seen(Ok(()))
    ));
    let node = serve_status(
        StatusCode::SERVICE_UNAVAILABLE,
        r#"{"error":"automaton controller unavailable"}"#,
    )
    .await;
    assert!(
        matches!(quiet_run(node, 1, None).await, StreamEnd::Seen(Err(CloudError::Node {message,..})) if message.contains("without a reply"))
    );
}

#[tokio::test]
async fn active_or_uncertain_status_waits_for_the_real_end_despite_a_reply() {
    let end = quiet_run(serve().await, 0, Some("still active")).await;
    assert!(matches!(end, StreamEnd::Seen(Ok(()))));
    for (code, body) in [
        (StatusCode::OK, "broken"),
        (StatusCode::OK, "{}"),
        (StatusCode::NOT_FOUND, "{}"),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"error":"automaton proxy error"}"#,
        ),
    ] {
        let end = quiet_run(serve_status(code, body).await, 0, Some("Could not verify")).await;
        assert!(matches!(end, StreamEnd::Seen(Ok(()))));
    }
}
