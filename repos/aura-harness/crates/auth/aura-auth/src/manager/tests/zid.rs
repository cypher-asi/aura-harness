//! The zID session: signing in and out, and a fresh access token.

use super::*;
use crate::identity::Identity;
use aura_core_auth::ZidSession;

/// A zID provider in memory: sign-ins always work, each refresh rotates
/// the tokens, and a planted outcome fails the next refresh.
#[derive(Default)]
pub(super) struct FakeZid {
    refreshes: AtomicUsize,
    revokes: AtomicUsize,
    /// What the next refresh fails with
    refresh_outcome: Mutex<Option<ProviderError>>,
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
