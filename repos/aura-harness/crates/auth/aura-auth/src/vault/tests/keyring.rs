//! The vault over a keyring that hangs or lags.

use super::*;
use crate::vault::os_keyring::fake::FakeKeyring;
use crate::AuthError;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(windows)]
fn assert_no_plan_parts(part: impl Fn(usize, usize) -> ::keyring::Entry) {
    for bank in 0..2 {
        for i in 0..32 {
            assert!(matches!(
                part(bank, i).get_password(),
                Err(::keyring::Error::NoEntry)
            ));
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "writes and removes disposable Windows Credential Manager entries"]
fn oversized_chatgpt_tokens_in_windows_credential_manager() {
    round_trip_large_plan(ProviderKind::Chatgpt);
}

#[cfg(windows)]
#[test]
#[ignore = "writes and removes disposable Windows Credential Manager entries"]
fn oversized_grok_tokens_in_windows_credential_manager() {
    round_trip_large_plan(ProviderKind::Grok);
}

#[cfg(windows)]
fn round_trip_large_plan(kind: ProviderKind) {
    let dir = tempfile::tempdir().unwrap();
    let id = format!("size-test-{}", uuid::Uuid::new_v4());
    let user = format!("{}:{id}", kind.id());
    let plan = link(&id, Owner::Local, kind);
    let keyring = Keyring::system();
    let vault = Vault::with_keyring(dir.path(), keyring.clone());
    let mut large = tokens(&"synthetic-".repeat(410));
    large.id_token = Some("example".repeat(300));
    let raw = ::keyring::Entry::new("aura", &user).unwrap();
    assert!(matches!(raw.get_password(), Err(::keyring::Error::NoEntry)));
    assert!(matches!(
        raw.set_password(&serde_json::to_string(&large).unwrap()),
        Err(::keyring::Error::TooLong(_, 2560))
    ));
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), AuthError> {
            vault.put_link(&plan, &large)?;
            let part = |bank, index| {
                ::keyring::Entry::new("aura", &format!("plan-part:{user}:{bank}:{index}")).unwrap()
            };
            assert!(part(0, 0).get_password().is_ok());
            let reopened = Vault::with_keyring(dir.path(), keyring.clone());
            let saved = reopened.read_tokens(&plan)?.unwrap();
            assert_eq!(saved.access_token, large.access_token);
            assert_eq!(saved.id_token, large.id_token);
            assert_eq!(saved.refresh_token, large.refresh_token);
            let refreshed = tokens(&"updated".repeat(420));
            reopened.save_tokens(&plan, &refreshed)?;
            assert!(matches!(
                part(0, 0).get_password(),
                Err(::keyring::Error::NoEntry)
            ));
            assert!(part(1, 0).get_password().is_ok());
            reopened.forget_tokens(&plan);
            assert_eq!(
                reopened.read_tokens(&plan)?.unwrap().access_token,
                refreshed.access_token
            );
            assert!(!dir
                .path()
                .join("auth/secrets")
                .join(format!("{id}.json"))
                .exists());
            reopened.remove_link(&plan)?;
            assert!(matches!(raw.get_password(), Err(::keyring::Error::NoEntry)));
            assert_no_plan_parts(part);
            Ok(())
        }));
    keyring.delete(&user).unwrap();
    outcome.unwrap().unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "writes and removes a disposable Windows Credential Manager entry"]
fn remove_plan_from_windows_credential_manager() {
    for kind in [ProviderKind::Chatgpt, ProviderKind::Grok] {
        remove_windows_plan(kind);
    }
}

#[cfg(windows)]
fn remove_windows_plan(kind: ProviderKind) {
    let dir = tempfile::tempdir().unwrap();
    let id = format!("unlink-test-{}", uuid::Uuid::new_v4());
    let user = format!("{}:{id}", kind.id());
    let plan = link(&id, Owner::Local, kind);
    let keyring = Keyring::system();
    assert!(keyring.read(&user).unwrap().is_none());
    let vault = Vault::with_keyring(dir.path(), keyring.clone());
    vault.put_link(&plan, &tokens("synthetic")).unwrap();
    let saved = keyring.read(&user);
    let removed = vault.remove_link(&plan);
    let after = keyring.read(&user);
    // Clean up the test entry even if the code under test missed it.
    keyring.delete(&user).unwrap();
    assert!(saved.unwrap().is_some());
    removed.unwrap();
    assert!(after.unwrap().is_none());
}

#[test]
fn removing_a_plan_clears_every_local_copy_and_preserves_the_other_account() {
    let dir = tempfile::tempdir().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(Duration::from_secs(5));
    let vault = Vault::with_keyring(dir.path(), keyring.clone());
    let plan = link("one", Owner::Local, ProviderKind::Chatgpt);
    let other = account("two", Owner::Local, ProviderKind::Chatgpt, "second");
    vault.put_link(&plan, &tokens("original")).unwrap();
    vault.put_link(&other, &tokens("other")).unwrap();
    fake.lock_keyring();
    vault.save_tokens(&plan, &tokens("newer")).unwrap();
    crate::vault::unlock(&keyring).unwrap();
    let secrets = dir.path().join("auth/secrets");
    let file = secrets.join("one.json");
    assert!(file.exists() && fake.entry("chatgpt:one").is_some());
    for name in ["one.json.tmp", "one.json.sealing", "one.json.sealing.tmp"] {
        std::fs::copy(&file, secrets.join(name)).unwrap();
    }
    vault.remove_link(&plan).unwrap();
    assert!(vault.tokens(&plan).is_none());
    assert!(fake.entry("chatgpt:one").is_none());
    assert!(secrets.read_dir().unwrap().next().is_none());
    let reopened = Vault::with_keyring(dir.path(), keyring);
    assert!(reopened.link_by_id(&Owner::Local, "one").is_none());
    assert_eq!(reopened.tokens(&other).unwrap().access_token, "other");
}

#[test]
fn a_locked_keyring_leaves_removal_retryable_even_after_file_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(Duration::from_secs(5));
    let vault = Vault::with_keyring(dir.path(), keyring.clone());
    let plan = link("one", Owner::Local, ProviderKind::Claude);
    vault.put_link(&plan, &tokens("original")).unwrap();
    fake.lock_keyring();
    vault.save_tokens(&plan, &tokens("fallback")).unwrap();
    assert!(vault.remove_link(&plan).unwrap_err().is_keyring_locked());
    assert!(vault.link_by_id(&Owner::Local, "one").is_some());
    assert!(!dir.path().join("auth/secrets/one.json").exists());
    assert!(fake.entry("claude:one").is_some());
    crate::vault::unlock(&keyring).unwrap();
    vault.remove_link(&plan).unwrap();
    assert!(fake.entry("claude:one").is_none());
    assert!(vault.links_for(&Owner::Local).is_empty());
}

#[test]
fn a_staged_file_error_does_not_report_success_or_skip_the_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let plan = link("one", Owner::Local, ProviderKind::OpenRouter);
    vault.put_link(&plan, &tokens("key")).unwrap();
    let secrets = dir.path().join("auth/secrets");
    let blocked = secrets.join("one.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(secrets.join("one.json.sealing"), "staged").unwrap();
    assert!(vault.remove_link(&plan).is_err());
    assert!(vault.link_by_id(&Owner::Local, "one").is_some());
    assert!(!secrets.join("one.json").exists());
    assert!(!secrets.join("one.json.sealing").exists());
    std::fs::remove_dir(blocked).unwrap();
    vault.remove_link(&plan).unwrap();
    assert!(vault.links_for(&Owner::Local).is_empty());
}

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
