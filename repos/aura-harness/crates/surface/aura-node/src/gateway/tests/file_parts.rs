// `/api/read-file-part`: a workspace file's raw bytes, one bounded
// range at a time, with its whole size; nothing outside the workspace.

use super::support::*;
use crate::gateway::*;
use axum::body::Body;
use axum::http::StatusCode;
use tower::util::ServiceExt;

/// The status, `x-file-size` and body of reading `path` at `range`.
async fn part(
    state: RouterState,
    path: &std::path::Path,
    range: &str,
) -> (StatusCode, Option<String>, Vec<u8>) {
    let uri = format!(
        "/api/read-file-part?path={}{range}",
        urlencode(&path.to_string_lossy())
    );
    let req = authed_request().uri(uri).body(Body::empty()).unwrap();
    let resp = create_router(state).oneshot(req).await.unwrap();
    let status = resp.status();
    let size = resp
        .headers()
        .get("x-file-size")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, size, body.to_vec())
}

#[tokio::test]
async fn a_binary_file_reads_back_range_by_range() {
    let (state, tmp) = test_router_state_with_workspace();
    let file = tmp.path().join("workspaces").join("clip.mp4");
    let bytes: Vec<u8> = (0..=255u8).cycle().take(5 * 1024 * 1024 + 7).collect();
    std::fs::write(&file, &bytes).unwrap();

    let (status, size, first) = part(state.clone(), &file, "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(size.as_deref(), Some(bytes.len().to_string().as_str()));
    assert_eq!(first, bytes[..4 * 1024 * 1024]);

    let (_, _, rest) = part(state.clone(), &file, "&offset=4194304&len=99999999").await;
    assert_eq!(rest, bytes[4 * 1024 * 1024..]);

    let (_, _, middle) = part(state.clone(), &file, "&offset=10&len=5").await;
    assert_eq!(middle, bytes[10..15]);

    let (status, _, past) = part(state, &file, "&offset=99999999").await;
    assert_eq!((status, past.len()), (StatusCode::OK, 0));
}

#[tokio::test]
async fn a_part_outside_the_workspace_is_refused() {
    let (state, tmp) = test_router_state_with_workspace();
    std::fs::write(tmp.path().join("secret.bin"), b"top-secret").unwrap();
    let traversal = tmp.path().join("workspaces").join("..").join("secret.bin");

    let (status, _, body) = part(state, &traversal, "").await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!String::from_utf8_lossy(&body).contains("top-secret"));
}
