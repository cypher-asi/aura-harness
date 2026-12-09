use super::*;
use aura_core_notes::NotePath;

#[test]
fn the_state_round_trips_and_polls_are_textcats() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sync").join("home.json");
    let mut state = SyncState::linked("00000000-0000-4000-8000-000000000001");
    state.cursor = 42;
    state.last_full_ms = 7;
    state.base.insert(
        NotePath::new("a/b.md").unwrap(),
        Base {
            version: 3,
            sha256: Some("ab".into()),
            local: Some(Stamp {
                size: 2,
                mtime_ms: 9,
            }),
        },
    );
    state.base.insert(
        NotePath::new("gone.md").unwrap(),
        Base {
            version: 4,
            sha256: None,
            local: None,
        },
    );
    state.save(&file).unwrap();
    assert_eq!(SyncState::load(&file), Some(state));
    assert_eq!(SyncState::load(&dir.path().join("none.json")), None);
    assert_eq!(poll_interval(true), Duration::from_secs(5));
    assert_eq!(poll_interval(false), Duration::from_secs(60));
    assert_eq!(FULL_READ_EVERY, Duration::from_secs(600));
}

#[test]
fn only_sign_out_a_gone_library_and_offline_end_a_pass() {
    let path = NotePath::new("a.md").unwrap();
    assert!(CloudError::SignedOut.ends_pass());
    assert!(CloudError::LibraryGone("l".into()).ends_pass());
    assert!(CloudError::Offline("x".into()).ends_pass());
    assert!(!CloudError::Changed(path.clone()).ends_pass());
    assert!(CloudError::Changed(path).reruns_soon());
    assert!(!CloudError::SignedOut.reruns_soon());
}
