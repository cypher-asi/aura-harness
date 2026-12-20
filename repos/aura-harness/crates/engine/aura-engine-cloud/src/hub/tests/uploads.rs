//! A turn's files reach its node before its prompt: in parts to a node
//! that takes them, inside the prompt to one that doesn't.

use super::super::node_client::NodeClient;
use super::super::request::{TurnAsk, TurnUpload};
use super::super::turn::RemoteEvent;
use super::turn_input::claimed_naming;
use super::*;
use aura_config::BoxdToken;
use aura_core_protocol::cloud::{UploadPart, UploadProgress, UPLOAD_PARTS, UPLOAD_PART_PATH};
use aura_core_types::attachments::{AttachmentKind, AttachmentRef, UploadId};
use aura_exec_tools::uploads::{IncomingPart, UploadStore};
use axum::extract::{Query, State};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// A node keeping the parts it is sent in `store`.
async fn node(store: UploadStore) -> NodeClient {
    async fn take(
        State(store): State<UploadStore>,
        Query(part): Query<UploadPart>,
        body: bytes::Bytes,
    ) -> axum::Json<UploadProgress> {
        let id = UploadId::parse(&part.upload_id).expect("id");
        let incoming = IncomingPart {
            offset: part.offset,
            size: part.size,
            data: &body,
        };
        let held = (store.receive_part(&id, &part.name, incoming).await).expect("part");
        axum::Json(UploadProgress {
            offset: held.offset,
            complete: held.complete,
        })
    }
    let app = axum::Router::new()
        .route(UPLOAD_PART_PATH, axum::routing::put(take))
        .with_state(store);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    NodeClient::new("n1", base, BoxdToken::new("t"))
}

/// The file `name` of `bytes` bytes in `dir`, as a turn carries it. Its
/// contents are zeros (a sparse file), so a large one costs nothing.
fn upload(dir: &Path, name: &str, kind: AttachmentKind, bytes: u64) -> TurnUpload {
    let path = dir.join(name);
    let file = std::fs::File::create(&path).expect("create");
    file.set_len(bytes).expect("size");
    TurnUpload {
        reference: AttachmentRef {
            upload_id: UploadId::parse("1764590000000-3fa2c1").expect("id"),
            name: name.to_string(),
            media_type: "application/octet-stream".to_string(),
            kind,
            bytes,
            label: 1,
        },
        path,
    }
}

/// What `deliver_uploads` did for a turn carrying `uploads`: whether the
/// turn may go on, its ask afterwards and what its stream showed.
async fn deliver(
    hub: &CloudHub,
    node: &NodeClient,
    agent: AgentId,
    uploads: Vec<TurnUpload>,
    cancel: &CancellationToken,
) -> (bool, TurnAsk, Vec<RemoteEvent>) {
    let mut ask = TurnAsk {
        prompt: "read [file 1]".into(),
        uploads,
        ..TurnAsk::default()
    };
    let (tx, mut rx) = mpsc::channel(64);
    let went = hub
        .deliver_uploads(node, &agent.to_hex(), &mut ask, &tx, cancel)
        .await;
    drop(tx);
    let mut shown = Vec::new();
    while let Some(event) = rx.recv().await {
        shown.push(event);
    }
    (went, ask, shown)
}

#[tokio::test]
async fn a_file_over_the_old_limit_goes_ahead_in_parts_and_the_prompt_carries_no_bytes() {
    let (hub, dir, agent) = claimed_naming(&[UPLOAD_PARTS]).await;
    let received = UploadStore::new(dir.path().join("node"));
    let node = node(received.clone()).await;
    // 12 MiB: over the 10 MiB one message used to hold.
    let big = upload(
        dir.path(),
        "disk.img",
        AttachmentKind::File,
        12 * 1024 * 1024,
    );
    let reference = big.reference.clone();

    let (went, ask, shown) =
        deliver(&hub, &node, agent, vec![big], &CancellationToken::new()).await;

    assert!(went, "{shown:?}");
    assert!(ask.uploads.is_empty());
    let [sent] = ask.attachments.as_slice() else {
        panic!("one attachment: {:?}", ask.attachments);
    };
    assert_eq!(sent.data, "", "no bytes in the prompt");
    assert_eq!(sent.bytes, Some(reference.bytes));
    assert_eq!(sent.type_, "file");
    assert_eq!(sent.name.as_deref(), Some("disk.img"));
    assert_eq!(sent.upload_id.as_deref(), Some("1764590000000-3fa2c1"));
    let frame = serde_json::to_string(&sent).expect("json");
    assert!(
        frame.len() < 1024,
        "the prompt stays small: {}",
        frame.len()
    );
    assert!(received.received(&reference).is_some(), "the node has it");
    let statuses: Vec<&str> = shown
        .iter()
        .filter_map(|event| match event {
            RemoteEvent::Status(status) => Some(status.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        statuses.contains(&"Sending disk.img to its machine: 100%"),
        "{statuses:?}"
    );
}

#[tokio::test]
async fn a_node_that_takes_no_parts_gets_small_files_in_the_prompt_and_is_asked_to_update_for_large_ones(
) {
    let (hub, dir, agent) = claimed_naming(&[]).await;
    let received = UploadStore::new(dir.path().join("node"));
    let node = node(received.clone()).await;
    let small = upload(dir.path(), "notes.txt", AttachmentKind::File, 5);
    let (went, ask, _) = deliver(&hub, &node, agent, vec![small], &CancellationToken::new()).await;
    assert!(went);
    assert_eq!(ask.attachments[0].data, "AAAAAAA=", "five zero bytes");
    assert_eq!(ask.attachments[0].bytes, None);
    assert!(!dir.path().join("node").exists(), "nothing was sent ahead");

    let big = upload(
        dir.path(),
        "disk.img",
        AttachmentKind::File,
        11 * 1024 * 1024,
    );
    let (went, ask, shown) =
        deliver(&hub, &node, agent, vec![big], &CancellationToken::new()).await;
    assert!(!went);
    assert!(ask.attachments.is_empty());
    let [RemoteEvent::Failed(why)] = shown.as_slice() else {
        panic!("the turn fails: {shown:?}");
    };
    assert!(why.contains("older Aura"), "{why}");
    assert!(!why.contains("10 M"), "no limit is named: {why}");
}

#[tokio::test]
async fn a_file_that_cannot_be_sent_or_a_stopped_turn_never_starts() {
    let (hub, dir, agent) = claimed_naming(&[UPLOAD_PARTS]).await;
    let node = node(UploadStore::new(dir.path().join("node"))).await;
    let mut gone = upload(dir.path(), "gone.bin", AttachmentKind::File, 3);
    std::fs::remove_file(&gone.path).expect("remove");
    gone.path = dir.path().join("gone.bin");
    let (went, _, shown) = deliver(&hub, &node, agent, vec![gone], &CancellationToken::new()).await;
    assert!(!went);
    let [RemoteEvent::Failed(why)] = shown.as_slice() else {
        panic!("the turn fails: {shown:?}");
    };
    assert!(why.starts_with("Attachment gone.bin was not sent"), "{why}");

    let stopped = CancellationToken::new();
    stopped.cancel();
    let file = upload(dir.path(), "a.bin", AttachmentKind::File, 3);
    let (went, _, shown) = deliver(&hub, &node, agent, vec![file], &stopped).await;
    assert!(!went);
    assert!(
        matches!(shown.as_slice(), [RemoteEvent::Failed(why)] if why.contains("stopped")),
        "{shown:?}"
    );

    // A turn without files has nothing to wait for.
    let (went, ask, shown) = deliver(&hub, &node, agent, Vec::new(), &stopped).await;
    assert!(went && ask.attachments.is_empty() && shown.is_empty());
}
