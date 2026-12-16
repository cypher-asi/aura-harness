//! Starts that failed for the cloud build may go on once that file is no
//! longer the one the last base build refused.

use super::*;
use crate::snapshots::CHECK_PROTOCOL;

#[tokio::test]
async fn a_refused_cloud_build_changes_only_with_its_bytes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let binary = dir.path().join("aura-linux");
    std::fs::write(&binary, b"old aura build").expect("write");
    let store: Arc<dyn Store> =
        Arc::new(RocksStore::open(dir.path().join("db"), false).expect("open"));
    let fake = FakeProvider::new();
    fake.on_exec(Arc::new(|_, command, _| crate::ExecOutput {
        exit_code: 0,
        stdout: if command == CHECK_PROTOCOL {
            b"0\n".to_vec()
        } else {
            Vec::new()
        },
        stderr: Vec::new(),
    }));
    let hub = CloudHub::new(
        CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Upload(binary.clone()),
    )
    .expect("hub");
    assert!(hub.cloud_binary_changed().await, "nothing refused yet");

    let err = hub.snapshots.ensure_base().await.expect_err("too old");
    assert!(err.is_cloud_binary(), "{err:?}");
    assert!(!hub.cloud_binary_changed().await);
    assert_eq!(hub.build_to_install(None).await, None, "refused bytes");
    std::fs::write(&binary, b"old aura build").expect("the same bytes again");
    assert!(!hub.cloud_binary_changed().await, "the same build");
    assert_eq!(hub.cloud_binary_rebuild_log(), None, "no script in tests");

    std::fs::write(&binary, b"a newer aura build").expect("write");
    assert!(hub.cloud_binary_changed().await);
}
