//! The vault over a keyring that hangs or lags.

use super::*;
use crate::vault::os_keyring::fake::FakeKeyring;
use crate::AuthError;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// With one worker thread, the heartbeat can only keep beating while the
/// read waits if the wait gave that worker up.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_hung_keyring_does_not_stop_the_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(Duration::from_millis(300));
    fake.hold("");
    let vault = Vault::with_keyring(dir.path(), keyring);
    let link = link("l1", Owner::Local, ProviderKind::Claude);

    let beats = Arc::new(AtomicUsize::new(0));
    let heartbeat = tokio::spawn({
        let beats = Arc::clone(&beats);
        async move {
            loop {
                tokio::time::sleep(Duration::from_millis(5)).await;
                beats.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    let read = tokio::spawn(async move {
        let before = beats.load(Ordering::SeqCst);
        let read = vault.read_tokens(&link);
        (read, beats.load(Ordering::SeqCst) - before)
    });
    let (read, beats_meanwhile) = read.await.unwrap();
    heartbeat.abort();
    fake.release();

    assert!(
        beats_meanwhile >= 5,
        "the heartbeat beat {beats_meanwhile} times while the keyring hung"
    );
    let err = read.unwrap_err();
    assert!(matches!(err, AuthError::CredentialKeyring(_)), "{err:?}");
    let said = err.to_string();
    assert!(said.contains("did not answer within 300ms"), "{said}");
    assert!(said.contains("aura/claude:l1"), "{said}");
}

#[test]
fn a_stale_zid_session_is_served_while_one_read_refreshes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(Duration::from_secs(10));
    let session = session_json;
    fake.put("zid", &session("before"));
    let vault = Vault::with_keyring(dir.path(), keyring);
    assert_eq!(vault.zid_session().unwrap().identity_id, "before");

    fake.put("zid", &session("after"));
    fake.hold("zid");
    vault.age_zid_session();
    let started = Instant::now();
    assert_eq!(vault.zid_session().unwrap().identity_id, "before");
    assert_eq!(vault.zid_session().unwrap().identity_id, "before");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "served without waiting: {:?}",
        started.elapsed()
    );

    fake.release();
    let give_up = Instant::now() + Duration::from_secs(10);
    while vault.zid_session().unwrap().identity_id != "after" {
        assert!(Instant::now() < give_up, "the refresh never landed");
        std::thread::yield_now();
    }
    assert_eq!(
        fake.calls(),
        vec!["read zid", "read zid"],
        "one refresh, however often it was asked"
    );
}

#[test]
fn a_refresh_from_before_a_sign_out_does_not_sign_back_in() {
    let dir = tempfile::tempdir().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(Duration::from_secs(10));
    let stored = &session_json("u");
    fake.put("zid", stored);
    let vault = Vault::with_keyring(dir.path(), keyring);
    assert!(vault.zid_session().is_some());

    vault.clear_zid_session().unwrap();
    // A refresh that began before the sign-out (generation 0) and read
    // the session it removed.
    fake.put("zid", stored);
    vault.finish_zid_refresh(0);
    assert!(vault.zid_session().is_none(), "signed out stays signed out");
}

#[test]
fn after_an_unlock_forget_kept_reads_the_session_again() {
    let dir = tempfile::tempdir().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(Duration::from_secs(10));
    let stored = session_json;
    fake.put("zid", &stored("before"));
    let vault = Vault::with_keyring(dir.path(), keyring.clone());
    assert_eq!(vault.zid_session().unwrap().identity_id, "before");

    // Signed in again elsewhere while the keyring was locked: what is
    // kept is served until it is forgotten.
    fake.put("zid", &stored("after"));
    fake.lock_keyring();
    crate::vault::unlock(&keyring).unwrap();
    assert_eq!(vault.zid_session().unwrap().identity_id, "before");
    vault.forget_kept();
    assert_eq!(vault.zid_session().unwrap().identity_id, "after");
    assert_eq!(fake.calls(), vec!["read zid", "unlock", "read zid"]);
}
