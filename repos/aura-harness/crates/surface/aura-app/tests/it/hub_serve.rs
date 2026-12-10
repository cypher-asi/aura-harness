//! The hub with no UI (`aura hub serve`): it opens its session, drains
//! what a UI would be sent so no agent waits on one, stops cleanly when
//! told, with its store and key on disk for the next start.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_app::hub_serve::{serve_until, Served};
use aura_app::session::SessionOptions;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

/// Its homes and key file in temp folders, as a server's would be.
struct ServerHome {
    _home: TempDir,
    key: TempDir,
}

impl ServerHome {
    fn set() -> Self {
        let home = TempDir::new().unwrap();
        let key = TempDir::new().unwrap();
        std::env::set_var("HOME", home.path());
        std::env::set_var(aura_config::env::AURA_HOME, home.path().join(".aura"));
        std::env::set_var("AURA_STATE_KEY_FILE", key.path().join("store.key"));
        std::env::set_var("AURA_DEFAULT_MODEL", "claude-sonnet-4-5");
        Self { _home: home, key }
    }
}

/// Serve on `dir` until the session sent its UI something, then stop;
/// how many commands were drained.
async fn serve_once(dir: &std::path::Path) -> u64 {
    let options = SessionOptions {
        dir: Some(dir.to_path_buf()),
        provider: "mock".to_string(),
        ..SessionOptions::default()
    };
    let quit = CancellationToken::new();
    let served = Arc::new(Served::default());
    let serving = tokio::spawn({
        let (quit, served) = (quit.clone(), Arc::clone(&served));
        async move { serve_until(&options, quit, served, None).await }
    });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while served.drained.load(Ordering::Relaxed) == 0 {
        if serving.is_finished() {
            let ended = serving.await.expect("joined");
            panic!("the hub ended before it served: {ended:?}");
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the session sent nothing"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    quit.cancel();
    tokio::time::timeout(Duration::from_secs(60), serving)
        .await
        .expect("the hub stopped in time")
        .expect("joined")
        .expect("stopped cleanly");
    served.drained.load(Ordering::Relaxed)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hub_with_no_ui_drains_what_a_ui_would_get_and_stops_cleanly() {
    let home = ServerHome::set();
    let data = TempDir::new().unwrap();
    assert!(serve_once(data.path()).await > 0);
    assert!(
        home.key.path().join("store.key").exists(),
        "its key is a file"
    );
    // Its store is on disk, for the next process systemd starts.
    assert!(data.path().join("db").is_dir());
}
