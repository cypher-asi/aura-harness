//! `PUT /v1/cloud/upload-part`: a file of any size arrives in parts,
//! only from the hub, and only inside the received uploads.

use super::support::{claim, cloud_state, NODE_TOKEN};
use crate::gateway::{create_router, RouterState};
use aura_core_protocol::cloud::{UploadProgress, UPLOAD_PART_BYTES, UPLOAD_PART_PATH};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::util::ServiceExt;

const UPLOAD: &str = "1764590000000-3fa2c1";

/// `PUT` the part `data` at `offset` of the `size`-byte file `name` of
/// upload `id`, as `token`.
async fn put(
    state: &RouterState,
    token: Option<&str>,
    (id, name): (&str, &str),
    (offset, size): (u64, u64),
    data: Vec<u8>,
) -> (StatusCode, Option<UploadProgress>) {
    let name = percent_encoded(name);
    let uri = format!("{UPLOAD_PART_PATH}?upload_id={id}&name={name}&offset={offset}&size={size}");
    let mut request = Request::builder().method("PUT").uri(uri);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let response = create_router(state.clone())
        .oneshot(request.body(Body::from(data)).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, serde_json::from_slice(&bytes).ok())
}

/// `text` with everything but letters and digits percent-encoded.
fn percent_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => char::from(byte).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

fn received(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    dir.join("hub-uploads").join(UPLOAD).join(name)
}

#[tokio::test]
async fn a_file_over_the_old_limit_arrives_in_parts_and_resumes_where_it_broke() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let part = usize::try_from(UPLOAD_PART_BYTES).expect("part size");
    // 11 MiB and a bit: over the 10 MiB there used to be.
    let bytes: Vec<u8> = (0..11 * part + 321)
        .map(|i| u8::try_from(i % 251).expect("byte"))
        .collect();
    let size = bytes.len() as u64;
    let hub = Some(NODE_TOKEN);
    let file = (UPLOAD, "data set.bin");

    let mut offset = 0_usize;
    while offset < bytes.len() {
        let end = (offset + part).min(bytes.len());
        let (status, held) = put(
            &state,
            hub,
            file,
            (offset as u64, size),
            bytes[offset..end].to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "at {offset}");
        let held = held.expect("progress");
        assert_eq!(held.offset, end as u64);
        assert_eq!(held.complete, end == bytes.len());
        if offset == 3 * part {
            // The answer to this part was lost and the hub guessed wrong:
            // the node says where to go on, and nothing changed.
            let (_, held) = put(&state, hub, file, (99, size), vec![1, 2, 3]).await;
            assert_eq!(held.expect("progress").offset, end as u64);
        }
        if end < bytes.len() {
            assert!(
                !received(dir.path(), "data set.bin").exists(),
                "not whole yet"
            );
        }
        offset = end;
    }
    let kept = std::fs::read(received(dir.path(), "data set.bin")).expect("the file");
    assert!(kept == bytes, "what arrived is what was sent");
}

#[tokio::test]
async fn only_the_hub_sends_parts_and_nothing_lands_outside_the_uploads() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let file = (UPLOAD, "a.bin");
    for token in [None, Some("mesh-token-for-tests-0123")] {
        let (status, _) = put(&state, token, file, (0, 1), vec![1]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let hub = Some(NODE_TOKEN);
    for hostile in [
        ("../../etc", "a.bin"),
        (UPLOAD, "../a.bin"),
        (UPLOAD, ".bashrc"),
        (UPLOAD, "a/b.bin"),
        (UPLOAD, ""),
    ] {
        let (status, _) = put(&state, hub, hostile, (0, 1), vec![1]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{hostile:?}");
    }
    // A part past its file's end, an empty part and one over a MiB.
    let (status, _) = put(&state, hub, file, (0, 2), vec![1, 2, 3]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = put(&state, hub, file, (0, 2), Vec::new()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let over = usize::try_from(UPLOAD_PART_BYTES).expect("part size") + 1;
    let (status, _) = put(&state, hub, file, (0, 1 << 40), vec![0; over]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    assert!(!received(dir.path(), "a.bin").exists());
    assert!(!dir.path().join("a.bin").exists());
    assert!(!dir.path().join(".bashrc").exists());
}

#[tokio::test]
async fn a_node_that_is_no_cloud_node_has_no_such_route() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    // Not claimed: no hub, so no token opens it.
    let (status, _) = put(&state, Some(NODE_TOKEN), (UPLOAD, "a.bin"), (0, 1), vec![1]).await;
    assert_ne!(status, StatusCode::OK);
    assert!(!dir.path().join("hub-uploads").exists());
}
