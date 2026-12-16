//! Exercise the real resumable seed route, including the outer gateway timeout.
use super::super::seed::checkout::tests::committed_bundle;
use super::support::{cloud_state_in, node_claim, NODE_TOKEN};
use crate::gateway::create_router;
use aura_core_protocol::cloud::NodeRole;
use aura_engine_cloud::delta::HistoryBundle;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
    response::Response,
    Router,
};
use futures_util::{stream, StreamExt};
use std::{io, time::Duration};
use tempfile::TempDir;
use tokio::time;
use tower::ServiceExt;

struct Seed {
    router: Router,
    _data: TempDir,
    dest: TempDir,
    bundle: HistoryBundle,
    digest: String,
}

impl Seed {
    async fn new() -> Self {
        let bundle = committed_bundle().await;
        let digest = blake3::hash(&bundle.bytes).to_hex().to_string();
        let data = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let state = cloud_state_in(data.path(), Some(dest.path().to_owned()));
        let mut claim = node_claim();
        claim.node_id = "aura-vm-0123abcd4567ef890123456789abcdef".into();
        claim.owner = Some("0123abcd".into());
        claim.role = Some(NodeRole::Agent);
        claim.expires_in_secs = Some(3600);
        state.cloud.apply_claim(claim, 8080);
        Self {
            router: create_router(state),
            _data: data,
            dest,
            bundle,
            digest,
        }
    }

    fn request(&self, offset: Option<usize>, body: Body) -> Request<Body> {
        let mut builder = Request::builder()
            .uri("/v1/workspace/seed")
            .header("authorization", format!("Bearer {NODE_TOKEN}"))
            .header("x-aura-commit", &self.bundle.commit)
            .header("x-aura-branch", "aura/test-seed")
            .header("x-aura-size", self.bundle.bytes.len().to_string())
            .header("x-aura-digest", &self.digest);
        builder = match offset {
            Some(n) => builder
                .method(Method::POST)
                .header("x-aura-offset", n.to_string()),
            None => builder.method(Method::GET),
        };
        builder.body(body).unwrap()
    }

    async fn send(&self, request: Request<Body>) -> Response {
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn post(&self, offset: usize, body: Body) -> Response {
        self.send(self.request(Some(offset), body)).await
    }

    async fn probe(&self) -> Response {
        self.send(self.request(None, Body::empty())).await
    }

    async fn assert_offset(&self, offset: usize) {
        let response = self.probe().await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(response.headers()["x-aura-offset"], offset.to_string());
    }

    fn assert_done(&self, response: &Response) {
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(response.headers()["x-aura-commit"], self.bundle.commit);
    }

    async fn assert_unpublished(&self) {
        for name in [".git", "tracked"] {
            assert!(
                !tokio::fs::try_exists(self.dest.path().join(name))
                    .await
                    .unwrap(),
                "prematurely published {name}"
            );
        }
    }
}

// Resume even if a deadline cancels the sleep mid-chunk. Real filesystem and
// Git operations must run with a ticking clock, not Tokio's auto-advance.
async fn delay(seconds: u64) {
    struct Resume;
    impl Drop for Resume {
        fn drop(&mut self) {
            time::resume();
        }
    }
    time::pause();
    let _resume = Resume;
    time::sleep(Duration::from_secs(seconds)).await;
}

fn paced(bytes: &[u8], chunk_size: usize, seconds: u64) -> Body {
    let chunks: Vec<_> = bytes.chunks(chunk_size).map(<[u8]>::to_vec).collect();
    Body::from_stream(stream::iter(chunks).then(move |chunk| async move {
        delay(seconds).await;
        Ok::<_, io::Error>(chunk)
    }))
}

#[tokio::test]
async fn progress_keeps_upload_alive_past_180_seconds() {
    let seed = Seed::new().await;
    seed.assert_offset(0).await;
    let bytes = &seed.bundle.bytes;
    seed.assert_done(
        &seed
            .post(0, paced(bytes, bytes.len().div_ceil(4), 50))
            .await,
    );
    seed.assert_done(&seed.probe().await);
}

#[tokio::test]
async fn stalled_chunk_hits_60_second_idle_deadline() {
    let seed = Seed::new().await;
    let start = time::Instant::now();
    let response = seed.post(0, paced(&seed.bundle.bytes, 1, 90)).await;
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert!((60..62).contains(&start.elapsed().as_secs()));
    seed.assert_unpublished().await;
}

#[tokio::test]
async fn retry_does_not_restart_the_1800_second_deadline() {
    let seed = Seed::new().await;
    let bytes = &seed.bundle.bytes;
    assert!(bytes.len() > 37);
    let start = time::Instant::now();
    // Spend 1000 seconds making progress, then disconnect. Neither request
    // alone reaches the absolute deadline, and no gap reaches the idle limit.
    let first = seed.post(0, paced(&bytes[..20], 1, 50)).await;
    assert_eq!(first.status(), StatusCode::BAD_REQUEST);
    seed.assert_offset(20).await;
    let retry = seed.post(20, paced(&bytes[20..], 1, 50)).await;
    assert_eq!(retry.status(), StatusCode::REQUEST_TIMEOUT);
    assert!((1800..1802).contains(&start.elapsed().as_secs()));
    seed.assert_unpublished().await;
}

async fn assert_identity_pinned(seed: &Seed, split: usize) {
    let bytes = &seed.bundle.bytes;
    for (field, value) in [
        ("x-aura-branch", "aura/wrong".to_owned()),
        ("x-aura-commit", "1".repeat(seed.bundle.commit.len())),
        ("x-aura-size", (bytes.len() + 1).to_string()),
        ("x-aura-digest", "0".repeat(64)),
    ] {
        let mut request = seed.request(Some(split), Body::from(bytes[split..].to_vec()));
        request.headers_mut().insert(field, value.parse().unwrap());
        assert_eq!(
            seed.send(request).await.status(),
            StatusCode::CONFLICT,
            "{field}"
        );
    }
}

#[tokio::test]
async fn transport_error_and_early_eof_preserve_only_received_bytes() {
    let seed = Seed::new().await;
    let bytes = &seed.bundle.bytes;
    let split = bytes.len() / 3;
    let interrupted = Body::from_stream(stream::iter([
        Ok(bytes[..split].to_vec()),
        Err(io::Error::from(io::ErrorKind::ConnectionReset)),
    ]));
    assert_eq!(
        seed.post(0, interrupted).await.status(),
        StatusCode::BAD_REQUEST
    );
    seed.assert_offset(split).await;
    seed.assert_unpublished().await;
    assert_eq!(
        seed.post(0, Body::from(bytes.clone())).await.status(),
        StatusCode::LOCKED
    );
    assert_identity_pinned(&seed, split).await;
    seed.assert_offset(split).await;
    let short = Body::from(bytes[split..2 * split].to_vec());
    assert_eq!(
        seed.post(split, short).await.status(),
        StatusCode::BAD_REQUEST
    );
    seed.assert_offset(2 * split).await;
    seed.assert_unpublished().await;
    seed.assert_done(
        &seed
            .post(2 * split, Body::from(bytes[2 * split..].to_vec()))
            .await,
    );
    seed.assert_done(&seed.probe().await);
    assert_eq!(
        tokio::fs::read(seed.dest.path().join("tracked"))
            .await
            .unwrap(),
        b"published"
    );
}

#[tokio::test]
async fn valid_git_bundle_with_wrong_digest_is_not_published() {
    let mut seed = Seed::new().await;
    // Git could install this bundle; only whole-bundle verification rejects it.
    seed.digest = "0".repeat(64);
    let response = seed.post(0, Body::from(seed.bundle.bytes.clone())).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    seed.assert_unpublished().await;
}

#[tokio::test]
async fn legacy_seed_is_pinned_and_never_overwrites_a_checkout() {
    use aura_engine_cloud::workspace;
    let seed = Seed::new().await;
    let request = || {
        let mut request = seed.request(Some(0), Body::from(seed.bundle.bytes.clone()));
        for header in ["x-aura-offset", "x-aura-size", "x-aura-digest"] {
            request.headers_mut().remove(header);
        }
        request
            .headers_mut()
            .insert("content-length", seed.bundle.bytes.len().into());
        request
    };
    let mut bad = request();
    bad.headers_mut()
        .insert("x-aura-branch", "main".parse().unwrap());
    assert_eq!(seed.send(bad).await.status(), StatusCode::BAD_REQUEST);
    seed.assert_done(&seed.send(request()).await);
    assert_eq!(seed.send(request()).await.status(), StatusCode::CONFLICT);
    let git = seed.dest.path().join(".git");
    assert_eq!(
        tokio::fs::read_to_string(git.join("HEAD"))
            .await
            .unwrap()
            .trim(),
        "ref: refs/heads/aura/test-seed"
    );
    for reference in [workspace::BASE_REF, workspace::HUB_HEAD_REF] {
        assert_eq!(
            tokio::fs::read_to_string(git.join(reference))
                .await
                .unwrap()
                .trim(),
            seed.bundle.commit
        );
    }
}

#[tokio::test]
async fn interrupted_upload_cannot_replace_files_created_before_publication() {
    let seed = Seed::new().await;
    let bytes = &seed.bundle.bytes;
    assert_eq!(
        seed.post(0, Body::from(bytes[..1].to_vec())).await.status(),
        StatusCode::BAD_REQUEST
    );
    let file = seed.dest.path().join("tracked");
    tokio::fs::write(&file, "original").await.unwrap();
    assert_eq!(
        seed.post(1, Body::from(bytes[1..].to_vec())).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(tokio::fs::read(file).await.unwrap(), b"original");
}

#[tokio::test]
async fn publication_between_probe_and_retry_only_replays_the_receipt() {
    let seed = Seed::new().await;
    seed.assert_offset(0).await;
    seed.assert_done(&seed.post(0, Body::from(seed.bundle.bytes.clone())).await);
    let path = seed.dest.path().join("tracked");
    tokio::fs::write(&path, "local change").await.unwrap();
    seed.assert_done(&seed.post(0, Body::from(seed.bundle.bytes.clone())).await);
    assert_eq!(tokio::fs::read(path).await.unwrap(), b"local change");
}
