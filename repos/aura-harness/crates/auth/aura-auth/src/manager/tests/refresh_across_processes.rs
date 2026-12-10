//! Two aura processes over one vault never spend the same refresh token,
//! and a refused access token is refreshed rather than sent again.

use super::*;
use aura_core_auth::LinkStatus;

/// A second "process": its own manager, and so its own in-process
/// locks, over the same vault and the same provider.
fn second(dir: &std::path::Path, sub: &Arc<FakeSub>) -> AuthManager {
    AuthManager::with_identity(Vault::files_at(dir), Arc::new(FakeZid::default()))
        .with_subscription(sub.clone())
}

#[tokio::test]
async fn two_processes_refreshing_at_once_spend_the_refresh_token_once() {
    let dir = tempfile::tempdir().unwrap();
    let (first, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: 10,
            ..FakeSub::default()
        },
    );
    link_by_paste(&first).await;
    let other = second(dir.path(), &sub);
    let (a, b) = tokio::join!(
        first.inference_credential(ProviderKind::Claude),
        other.inference_credential(ProviderKind::Claude),
    );
    assert_eq!(
        sub.reuses.load(Ordering::SeqCst),
        0,
        "no refresh token was sent twice"
    );
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1);
    assert_eq!(a.unwrap().bearer, "access-1");
    assert_eq!(
        b.unwrap().bearer,
        "access-1",
        "the second read what the first kept"
    );
    let link = other.link(ProviderKind::Claude).unwrap();
    assert!(
        matches!(link.status, LinkStatus::Active),
        "{:?}",
        link.status
    );
}

#[tokio::test]
async fn a_hub_refreshing_early_and_a_session_refreshing_late_do_not_collide() {
    let dir = tempfile::tempdir().unwrap();
    let (session, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: 10,
            issued_ago: 3600,
            ..FakeSub::default()
        },
    );
    link_by_paste(&session).await;
    let hub = second(dir.path(), &sub);
    let owner = session.owner();
    let (a, b) = tokio::join!(
        session.inference_credential(ProviderKind::Claude),
        hub.inference_credential_ahead(&owner, ProviderKind::Claude, 15 * 60),
    );
    assert_eq!(sub.reuses.load(Ordering::SeqCst), 0);
    assert_eq!(a.unwrap().bearer, b.unwrap().bearer);
}

#[tokio::test]
async fn a_refused_access_token_is_refreshed_on_its_next_use() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    let link = link_by_paste(&manager).await;
    let before = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap();
    assert_eq!(before.bearer, "access-0");
    assert_eq!(
        sub.refreshes.load(Ordering::SeqCst),
        0,
        "an hour left: no refresh"
    );

    manager.refused(&link.id, "access-0");
    let after = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap();
    assert_eq!(after.bearer, "access-1", "refreshed, not resent");
    let again = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap();
    assert_eq!(again.bearer, "access-1", "the new token is not refused");
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_refused_token_whose_refresh_is_refused_asks_for_a_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    let link = link_by_paste(&manager).await;
    *sub.refresh_outcome.lock().unwrap() =
        Some(ProviderError::ReauthRequired("invalid_grant".into()));
    manager.refused(&link.id, "access-0");
    let err = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap_err();
    assert!(matches!(err, ProviderError::ReauthRequired(_)), "{err:?}");
    let link = manager.link(ProviderKind::Claude).unwrap();
    assert!(
        matches!(link.status, LinkStatus::ReauthRequired { .. }),
        "told plainly"
    );
}
