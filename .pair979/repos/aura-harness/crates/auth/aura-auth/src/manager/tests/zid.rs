//! The ZID session: signing in and out, and a fresh access token.

use super::*;
use crate::identity::Identity;
use aura_core_auth::ZidSession;

/// A ZID provider in memory: sign-ins always work, each refresh rotates
/// the tokens, and a planted outcome fails the next refresh.
#[derive(Default)]
pub(super) struct FakeZid {
    refreshes: AtomicUsize,
    revokes: AtomicUsize,
    /// What the next refresh fails with
    refresh_outcome: Mutex<Option<ProviderError>>,
    pause: Option<(tokio::sync::Notify, tokio::sync::Notify)>,
    /// How long a sign-in's access token lasts, in seconds; 0 is 900
    expires_in: i64,
}

#[async_trait]
impl IdentityProvider for FakeZid {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Zid
    }

    async fn login(&self, email: &str, _password: &str) -> Result<ZidSession, ProviderError> {
        let lasts = if self.expires_in == 0 {
            900
        } else {
            self.expires_in
        };
        Ok(ZidSession {
            access_token: format!("jwt-{email}-0"),
            refresh_token: "rt-0".into(),
            session_id: format!("s-{email}"),
            machine_id: "m".into(),
            identity_id: format!("user-{email}"),
            email: email.to_string(),
            expires_at: Utc::now() + Duration::seconds(lasts),
            created_at: Utc::now(),
        })
    }

    async fn refresh(&self, session: &ZidSession) -> Result<ZidSession, ProviderError> {
        if let Some((started, proceed)) = &self.pause {
            started.notify_one();
            proceed.notified().await;
        }
        if let Some(error) = self.refresh_outcome.lock().unwrap().take() {
            return Err(error);
        }
        let n = self.refreshes.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(ZidSession {
            access_token: format!("jwt-{}-{n}", session.email),
            refresh_token: format!("rt-{n}"),
            expires_at: Utc::now() + Duration::seconds(900),
            ..session.clone()
        })
    }

    async fn logout(&self, _session: &ZidSession) {
        self.revokes.fetch_add(1, Ordering::SeqCst);
    }
}

fn zid_manager(dir: &std::path::Path, zid: &Arc<FakeZid>) -> AuthManager {
    AuthManager::with_identity(
        Vault::files_at(dir),
        Arc::clone(zid) as Arc<dyn IdentityProvider>,
    )
}

fn expiring() -> Arc<FakeZid> {
    Arc::new(FakeZid {
        expires_in: 10,
        ..FakeZid::default()
    })
}

#[tokio::test]
async fn a_fresh_token_is_given_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let zid = Arc::new(FakeZid::default());
    let manager = zid_manager(dir.path(), &zid);
    assert!(manager.zid_access_token(60).await.unwrap().is_none());
    manager.login_zid("alice", "pw").await.unwrap();
    let token = manager.zid_access_token(60).await.unwrap().unwrap();
    assert_eq!(token.as_str(), "jwt-alice-0");
    assert_eq!(zid.refreshes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_token_close_to_expiry_is_renewed_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let zid = expiring();
    let manager = zid_manager(dir.path(), &zid);
    manager.login_zid("alice", "pw").await.unwrap();
    let renewals = manager.renewals();
    let before = *renewals.borrow();

    let token = manager.zid_access_token(60).await.unwrap().unwrap();
    assert_eq!(token.as_str(), "jwt-alice-1");
    assert_ne!(*renewals.borrow(), before, "a renewal is announced");
    let stored = Vault::files_at(dir.path()).zid_session().unwrap();
    assert_eq!(stored.refresh_token, "rt-1");
    assert_eq!(stored.session_id, "s-alice");
}

#[tokio::test]
async fn two_processes_due_at_once_spend_the_refresh_token_once() {
    let dir = tempfile::tempdir().unwrap();
    let zid = expiring();
    let first = zid_manager(dir.path(), &zid);
    first.login_zid("alice", "pw").await.unwrap();
    let second = zid_manager(dir.path(), &zid);
    // The second reads the expiring session before the first renews it.
    assert!(second.vault().zid_session().is_some());

    let (a, b) = tokio::join!(first.zid_access_token(60), second.zid_access_token(60));
    assert_eq!(a.unwrap().unwrap().as_str(), "jwt-alice-1");
    assert_eq!(b.unwrap().unwrap().as_str(), "jwt-alice-1");
    assert_eq!(zid.refreshes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn cancelling_a_request_does_not_lose_the_rotated_session() {
    let dir = tempfile::tempdir().unwrap();
    let zid = Arc::new(FakeZid {
        expires_in: 10,
        pause: Some(Default::default()),
        ..FakeZid::default()
    });
    let manager = Arc::new(zid_manager(dir.path(), &zid));
    manager.login_zid("alice", "pw").await.unwrap();
    let mut renewed = manager.renewals();
    let caller = Arc::clone(&manager);
    let task = tokio::spawn(async move { caller.zid_access_token(60).await });
    let (started, proceed) = zid.pause.as_ref().unwrap();
    started.notified().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    proceed.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(3), renewed.changed())
        .await
        .unwrap()
        .unwrap();
    let stored = Vault::files_at(dir.path()).zid_session().unwrap();
    assert_eq!(stored.refresh_token, "rt-1");
}

#[tokio::test]
async fn inconclusive_renewal_keeps_the_owner_and_links_even_after_expiry() {
    for expires_in in [10, -10] {
        let dir = tempfile::tempdir().unwrap();
        let zid = Arc::new(FakeZid {
            expires_in,
            ..FakeZid::default()
        });
        let manager = zid_manager(dir.path(), &zid).with_subscription(Arc::new(FakeSub::default()));
        let session = manager.login_zid("alice", "pw").await.unwrap();
        let link = link_by_paste(&manager).await;
        *zid.refresh_outcome.lock().unwrap() = Some(ProviderError::Unavailable(
            "ZID renewal failed (403)".into(),
        ));
        let result = manager.zid_access_token(60).await;
        if expires_in > 0 {
            assert_eq!(result.unwrap().unwrap().as_str(), session.access_token);
        } else {
            assert!(result.is_err());
        }
        let reopened = zid_manager(dir.path(), &zid);
        assert_eq!(reopened.owner(), session.owner());
        assert_eq!(reopened.links()[0].id, link.id);
        assert_eq!(
            reopened
                .zid_access_token(60)
                .await
                .unwrap()
                .unwrap()
                .as_str(),
            "jwt-alice-1"
        );
    }
}

#[tokio::test]
async fn a_refused_renewal_signs_out() {
    let dir = tempfile::tempdir().unwrap();
    let zid = expiring();
    let manager = zid_manager(dir.path(), &zid);
    manager.login_zid("alice", "pw").await.unwrap();
    *zid.refresh_outcome.lock().unwrap() = Some(ProviderError::ReauthRequired("ended".into()));

    let error = manager.zid_access_token(60).await.unwrap_err();
    assert!(
        matches!(
            error,
            crate::AuthError::Provider(ProviderError::ReauthRequired(_))
        ),
        "{error}"
    );
    assert!(matches!(manager.identity(), Identity::Local));
    assert!(Vault::files_at(dir.path()).zid_session().is_none());
}

#[tokio::test]
async fn an_unreachable_zauth_keeps_a_token_that_still_works() {
    let dir = tempfile::tempdir().unwrap();
    let zid = expiring();
    let manager = zid_manager(dir.path(), &zid);
    manager.login_zid("alice", "pw").await.unwrap();
    *zid.refresh_outcome.lock().unwrap() = Some(ProviderError::Unavailable("down".into()));

    let token = manager.zid_access_token(60).await.unwrap().unwrap();
    assert_eq!(token.as_str(), "jwt-alice-0");
    assert!(manager.vault().zid_session().is_some(), "still signed in");
}

#[tokio::test]
async fn signing_out_revokes_and_clears_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let zid = Arc::new(FakeZid::default());
    let manager = zid_manager(dir.path(), &zid);
    manager.login_zid("alice", "pw").await.unwrap();
    let previous = manager.logout_zid().await.unwrap().unwrap();
    assert_eq!(previous.identity_id, "user-alice");
    assert_eq!(zid.revokes.load(Ordering::SeqCst), 1);
    assert!(manager.zid_access_token(60).await.unwrap().is_none());
    assert!(manager.logout_zid().await.unwrap().is_none());
    assert_eq!(zid.revokes.load(Ordering::SeqCst), 1, "nothing to revoke");
}

#[tokio::test]
async fn signing_in_deletes_the_old_zos_session() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("credentials.json");
    std::fs::write(&old, r#"{"access_token":"zos-jwt","user_id":"u"}"#).unwrap();
    let manager = zid_manager(dir.path(), &Arc::new(FakeZid::default()));
    assert!(matches!(manager.identity(), Identity::Local));
    manager.login_zid("alice", "pw").await.unwrap();
    assert!(!old.exists());
    assert_eq!(
        manager.owner(),
        Owner::Zid {
            user_id: "user-alice".into()
        }
    );
}

/// Capture actual normal-level output on the test runtime, not Debug on
/// the event inputs. No global subscriber shared with parallel tests.
fn capture(dir: &std::path::Path) -> tracing::subscriber::DefaultGuard {
    let log = std::fs::File::create(dir.join("events")).unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .without_time()
        .with_ansi(false)
        .with_writer(log)
        .finish();
    tracing::subscriber::set_default(subscriber)
}

#[test]
fn zid_restore_distinguishes_unknown_absent_and_invalid_without_poll_noise() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = capture(dir.path());
    let vault = Vault::files_at(dir.path());
    let path = dir.path().join("zid.json");
    std::fs::create_dir(&path).unwrap();
    for _ in 0..10 {
        assert!(vault.zid_session().is_none());
    }
    std::fs::remove_dir(&path).unwrap();
    assert!(vault.zid_session().is_none());
    std::fs::write(&path, r#"{"email":"PRIVATE","expires_at":"PRIVATE"}"#).unwrap();
    vault.forget_kept();
    assert!(vault.zid_session().is_none());
    let log = std::fs::read_to_string(dir.path().join("events")).unwrap();
    assert_eq!(log.matches("restore_start").count(), 1);
    assert_eq!(log.matches("restore_finish").count(), 4);
    assert_eq!(log.matches("unknown_unreadable").count(), 2);
    assert!(log.contains("retry=true"));
    assert!(log.contains("elapsed_ms="));
    assert!(log.find("restore_start").unwrap() < log.find("restore_finish").unwrap());
    assert!(log.find("absent").unwrap() < log.find("unknown_malformed").unwrap());
    assert!(!log.contains("PRIVATE"));
    assert!(!log.contains(&*dir.path().to_string_lossy()));
}

#[tokio::test]
async fn zid_refresh_logs_recovery_and_refusal_without_credentials_or_errors() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = capture(dir.path());
    let zid = Arc::new(FakeZid {
        expires_in: -60,
        ..FakeZid::default()
    });
    let manager = zid_manager(dir.path(), &zid);
    manager
        .login_zid("PRIVATE@example.invalid", "PRIVATE")
        .await
        .unwrap();
    manager.vault().forget_kept();
    for _ in 0..5 {
        *zid.refresh_outcome.lock().unwrap() =
            Some(ProviderError::Unavailable("PRIVATE error".into()));
        assert!(manager.zid_access_token(60).await.is_err());
    }
    assert!(manager.zid_access_token(60).await.unwrap().is_some());
    *zid.refresh_outcome.lock().unwrap() =
        Some(ProviderError::ReauthRequired("PRIVATE rejection".into()));
    assert!(manager.zid_access_token(1000).await.is_err());
    let log = std::fs::read_to_string(dir.path().join("events")).unwrap();
    assert_eq!(log.matches("transient").count(), 2);
    assert!(log.find("expired").unwrap() < log.find("transient").unwrap());
    assert!(log
        .lines()
        .any(|s| s.contains("renewed") && s.contains("retry=true")));
    assert!(log
        .lines()
        .any(|s| s.contains("early") && s.contains("rejected")));
    for secret in ["PRIVATE", "jwt-", "rt-0", "rt-1"] {
        assert!(!log.contains(secret));
    }
}

#[tokio::test]
async fn zid_early_transient_keeps_token_and_restore_can_recover() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = capture(dir.path());
    let zid = Arc::new(FakeZid::default());
    let manager = zid_manager(dir.path(), &zid);
    let path = dir.path().join("zid.json");
    std::fs::create_dir(&path).unwrap();
    assert!(manager.vault().zid_session().is_none());
    std::fs::remove_dir(path).unwrap();
    let session = zid.login("PRIVATE", "PRIVATE").await.unwrap();
    Vault::files_at(dir.path())
        .save_zid_session(&session)
        .unwrap();
    *zid.refresh_outcome.lock().unwrap() = Some(ProviderError::Unavailable("PRIVATE".into()));
    let token = manager.zid_access_token(1000).await.unwrap().unwrap();
    assert_eq!(*token, session.access_token);
    let log = std::fs::read_to_string(dir.path().join("events")).unwrap();
    assert!(log
        .lines()
        .any(|line| line.contains("restored") && line.contains("retry=true")));
    assert!(log
        .lines()
        .any(|line| line.contains("transient") && line.contains("fallback=true")));
    assert!(!log.contains("PRIVATE"));
}
