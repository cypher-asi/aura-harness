//! Sending a file in parts to a fake node that keeps what it is sent as
//! a node does (`UploadStore::receive_part`), and can be made to fail.

use super::*;
use aura_config::BoxdToken;
use aura_core_types::attachments::{AttachmentKind, UploadId};
use aura_exec_tools::uploads::{IncomingPart, UploadStore};
use axum::extract::{Query, State};
use axum::http::StatusCode as Status;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// What the fake does with request number `n` (from 0) besides, or
/// instead of, taking its part.
#[derive(Clone, Copy)]
enum Fault {
    /// Takes the part and answers 500: the answer is lost
    AnswerLost(usize),
    /// Answers `status` without taking the part
    Refuses(usize, Status),
    /// Answers `status` to everything
    Always(Status),
}

struct Fake {
    store: UploadStore,
    calls: AtomicUsize,
    fault: Option<Fault>,
}

async fn take(
    State(fake): State<Arc<Fake>>,
    Query(part): Query<UploadPart>,
    body: Bytes,
) -> Result<axum::Json<UploadProgress>, Status> {
    let call = fake.calls.fetch_add(1, Ordering::SeqCst);
    match fake.fault {
        Some(Fault::Always(status)) => return Err(status),
        Some(Fault::Refuses(n, status)) if n == call => return Err(status),
        _ => {}
    }
    assert!(body.len() as u64 <= UPLOAD_PART_BYTES, "a part over 1 MiB");
    let id = UploadId::parse(&part.upload_id).map_err(|_| Status::BAD_REQUEST)?;
    let incoming = IncomingPart {
        offset: part.offset,
        size: part.size,
        data: &body,
    };
    let held = (fake.store.receive_part(&id, &part.name, incoming).await)
        .map_err(|_| Status::BAD_REQUEST)?;
    if matches!(fake.fault, Some(Fault::AnswerLost(n)) if n == call) {
        return Err(Status::INTERNAL_SERVER_ERROR);
    }
    Ok(axum::Json(UploadProgress {
        offset: held.offset,
        complete: held.complete,
    }))
}

/// A node keeping what it is sent in `dir`, failing as `fault` says.
async fn node(dir: &Path, fault: Option<Fault>) -> (NodeClient, Arc<Fake>) {
    let fake = Arc::new(Fake {
        store: UploadStore::new(dir.join("hub-uploads")),
        calls: AtomicUsize::new(0),
        fault,
    });
    let app = axum::Router::new()
        .route(UPLOAD_PART_PATH, axum::routing::put(take))
        .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024))
        .with_state(Arc::clone(&fake));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (NodeClient::new("n1", base, BoxdToken::new("t")), fake)
}

/// A file of 3.5 MiB with a pattern, and the reference it is sent as.
fn file(dir: &Path) -> (PathBuf, AttachmentRef, Vec<u8>) {
    let bytes: Vec<u8> = (0..3 * 1024 * 1024 + 512 * 1024)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let path = dir.join("source.bin");
    std::fs::write(&path, &bytes).unwrap();
    let reference = AttachmentRef {
        upload_id: UploadId::parse("1764590000000-3fa2c1").unwrap(),
        name: "data set.bin".to_string(),
        media_type: "application/octet-stream".to_string(),
        kind: AttachmentKind::File,
        bytes: bytes.len() as u64,
        label: 1,
    };
    (path, reference, bytes)
}

fn kept(fake: &Fake, reference: &AttachmentRef) -> Option<Vec<u8>> {
    let path = fake.store.received(reference)?;
    std::fs::read(path).ok()
}

#[tokio::test]
async fn a_file_goes_in_parts_of_a_mib_and_arrives_intact() {
    let dir = tempfile::tempdir().unwrap();
    let (client, fake) = node(dir.path(), None).await;
    let (path, reference, bytes) = file(dir.path());
    let mut seen = Vec::new();

    client
        .send_upload(&reference, &path, |sent| seen.push(sent))
        .await
        .unwrap();

    assert_eq!(fake.calls.load(Ordering::SeqCst), 4, "3.5 MiB is 4 parts");
    let mib = 1024 * 1024;
    assert_eq!(seen, [mib, 2 * mib, 3 * mib, bytes.len() as u64]);
    assert!(kept(&fake, &reference).as_deref() == Some(&bytes[..]));
}

#[tokio::test]
async fn a_lost_answer_or_a_throttle_is_tried_again_and_the_file_is_still_intact() {
    let lost_first = Fault::AnswerLost(0);
    let lost_middle = Fault::AnswerLost(1);
    let lost_last = Fault::AnswerLost(3);
    let throttled = Fault::Refuses(2, Status::TOO_MANY_REQUESTS);
    let proxy_down = Fault::Refuses(1, Status::BAD_GATEWAY);
    for fault in [lost_first, lost_middle, lost_last, throttled, proxy_down] {
        let dir = tempfile::tempdir().unwrap();
        let (client, fake) = node(dir.path(), Some(fault)).await;
        let (path, reference, bytes) = file(dir.path());

        client.send_upload(&reference, &path, |_| {}).await.unwrap();

        assert_eq!(fake.calls.load(Ordering::SeqCst), 5, "one part went twice");
        assert!(kept(&fake, &reference).as_deref() == Some(&bytes[..]));
    }
}

#[tokio::test]
async fn a_full_disk_or_a_node_without_the_route_fails_at_once_and_says_so() {
    for (status, said) in [
        (Status::INSUFFICIENT_STORAGE, "507"),
        (Status::NOT_FOUND, "404"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (client, fake) = node(dir.path(), Some(Fault::Always(status))).await;
        let (path, reference, _) = file(dir.path());
        let err = client
            .send_upload(&reference, &path, |_| {})
            .await
            .unwrap_err();
        assert!(err.to_string().contains(said), "{err}");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1, "not tried again");
    }
}

#[tokio::test]
async fn a_node_that_stays_down_gives_up_after_its_tries() {
    let dir = tempfile::tempdir().unwrap();
    let down = Fault::Always(Status::INTERNAL_SERVER_ERROR);
    let (client, fake) = node(dir.path(), Some(down)).await;
    let (path, reference, _) = file(dir.path());
    let err = client.send_upload(&reference, &path, |_| {}).await;
    assert!(err.is_err());
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1 + RETRIES.len());
}

#[tokio::test]
async fn a_file_that_changed_or_is_gone_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let (client, fake) = node(dir.path(), None).await;
    let (path, mut reference, _) = file(dir.path());
    reference.bytes += 1;
    let err = client
        .send_upload(&reference, &path, |_| {})
        .await
        .unwrap_err();
    assert!(err.to_string().contains("changed"), "{err}");
    let gone = dir.path().join("gone.bin");
    let err = client
        .send_upload(&reference, &gone, |_| {})
        .await
        .unwrap_err();
    assert!(err.to_string().contains("data set.bin"), "{err}");
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_empty_file_goes_as_one_empty_part() {
    let dir = tempfile::tempdir().unwrap();
    let (client, fake) = node(dir.path(), None).await;
    let (_, mut reference, _) = file(dir.path());
    let path = dir.path().join("empty");
    std::fs::write(&path, b"").unwrap();
    reference.bytes = 0;
    client.send_upload(&reference, &path, |_| {}).await.unwrap();
    assert_eq!(kept(&fake, &reference).as_deref(), Some(&b""[..]));
}
