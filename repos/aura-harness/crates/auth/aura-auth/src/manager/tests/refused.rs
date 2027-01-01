//! A refused token is refreshed only when it is the one refused, and a
//! refusal that names no token is checked with the provider first.

use super::*;

fn linked_for_an_hour(dir: &std::path::Path, issued_ago: i64) -> (AuthManager, Arc<FakeSub>) {
    manager(
        dir,
        FakeSub {
            expires_in: 3600,
            issued_ago,
            ..FakeSub::default()
        },
    )
}

async fn bearer(manager: &AuthManager) -> String {
    manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap()
        .bearer
}

#[tokio::test]
async fn removing_a_plan_waits_for_a_refresh_and_clears_the_rotated_grant() {
    let dir = tempfile::tempdir().unwrap();
    let (auth, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: -1,
            refresh_pause: Some(Default::default()),
            ..FakeSub::default()
        },
    );
    let link = link_by_paste(&auth).await;
    let (started, resume) = sub.refresh_pause.as_ref().unwrap();
    let unlink = async {
        started.notified().await;
        let removal = auth.unlink(ProviderKind::Claude, Some(&link.id));
        tokio::pin!(removal);
        tokio::select! {
            biased;
            result = &mut removal => panic!("removed during refresh: {result:?}"),
            () = tokio::task::yield_now() => resume.notify_one(),
        }
        removal.await.unwrap().unwrap()
    };
    let (rotated, removed) = tokio::join!(bearer(&auth), unlink);
    assert_eq!(rotated, "access-1");
    assert_eq!(removed.id, link.id);
    let reopened = Vault::files_at(dir.path());
    assert!(reopened.link_by_id(&link.owner, &link.id).is_none());
    assert!(reopened.tokens(&link).is_none());
}

#[tokio::test]
async fn cancelling_a_model_call_cannot_lose_a_rotated_grant() {
    let dir = tempfile::tempdir().unwrap();
    let (auth, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: -1,
            refresh_pause: Some(Default::default()),
            ..FakeSub::default()
        },
    );
    link_by_paste(&auth).await;
    let mut renewals = auth.renewals();
    let auth = Arc::new(auth);
    let caller = Arc::clone(&auth);
    let task = tokio::spawn(async move { bearer(&caller).await });
    let (started, resume) = sub.refresh_pause.as_ref().unwrap();
    started.notified().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    resume.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(3), renewals.changed())
        .await
        .unwrap()
        .unwrap();
    let reopened =
        AuthManager::with_identity(Vault::files_at(dir.path()), Arc::new(FakeZid::default()))
            .with_subscription(sub.clone());
    assert_eq!(bearer(&reopened).await, "access-1");
    assert_eq!(sub.reuses.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_token_refused_after_another_process_replaced_it_is_not_refreshed_again() {
    let dir = tempfile::tempdir().unwrap();
    let (first, sub) = linked_for_an_hour(dir.path(), 0);
    let link = link_by_paste(&first).await;
    let other =
        AuthManager::with_identity(Vault::files_at(dir.path()), Arc::new(FakeZid::default()))
            .with_subscription(sub.clone());
    other.refused(&link.id, "access-0");
    assert_eq!(bearer(&other).await, "access-1");

    // A call of the first process, still in flight with the old token, is
    // refused: the newer token in the vault is not the one refused.
    first.refused(&link.id, "access-0");
    assert_eq!(bearer(&first).await, "access-1");
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1, "one refresh only");
}

#[tokio::test]
async fn a_recheck_keeps_a_token_the_provider_still_takes() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = linked_for_an_hour(dir.path(), 3600);
    link_by_paste(&manager).await;
    *sub.works.lock().unwrap() = Some(true);
    let found = manager.recheck_access_tokens().await;
    assert_eq!(found.working, 1);
    assert!(found.all_working());
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 0);
    assert_eq!(bearer(&manager).await, "access-0");
}

#[tokio::test]
async fn a_recheck_refreshes_a_token_the_provider_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = linked_for_an_hour(dir.path(), 0);
    link_by_paste(&manager).await;
    *sub.works.lock().unwrap() = Some(false);
    let found = manager.recheck_access_tokens().await;
    assert_eq!(found.renewed, 1);
    assert!(found.all_working());
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1);
    assert_eq!(bearer(&manager).await, "access-1", "the new token is sent");
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn without_an_answer_a_fresh_token_is_kept_and_an_old_one_refreshed() {
    let dir = tempfile::tempdir().unwrap();
    let (fresh, sub) = linked_for_an_hour(dir.path(), 60);
    link_by_paste(&fresh).await;
    let found = fresh.recheck_access_tokens().await;
    assert_eq!((found.working, found.renewed), (1, 0), "{found:?}");
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 0);

    let dir = tempfile::tempdir().unwrap();
    let (old, sub) = linked_for_an_hour(dir.path(), 3600);
    link_by_paste(&old).await;
    let found = old.recheck_access_tokens().await;
    assert_eq!((found.working, found.renewed), (0, 1), "{found:?}");
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_burst_of_refusals_costs_one_recheck() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = linked_for_an_hour(dir.path(), 3600);
    link_by_paste(&manager).await;
    *sub.works.lock().unwrap() = Some(false);
    let (a, b, c) = tokio::join!(
        manager.recheck_access_tokens(),
        manager.recheck_access_tokens(),
        manager.recheck_access_tokens(),
    );
    assert_eq!(a, b);
    assert_eq!(b, c);
    assert_eq!(sub.checks.load(Ordering::SeqCst), 1);
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_recheck_does_not_carry_over_after_sign_in_or_linking() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = linked_for_an_hour(dir.path(), 0);
    *sub.works.lock().unwrap() = Some(true);
    link_by_paste(&manager).await;
    assert!(manager.recheck_access_tokens().await.all_working());
    manager.login_zid("alice", "pw").await.unwrap();
    assert!(!manager.recheck_access_tokens().await.all_working());
    link_by_paste(&manager).await;
    assert!(manager.recheck_access_tokens().await.all_working());
    assert_eq!(sub.checks.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_recheck_refreshes_a_token_already_refused_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = linked_for_an_hour(dir.path(), 0);
    let link = link_by_paste(&manager).await;
    *sub.works.lock().unwrap() = Some(true);
    manager.refused(&link.id, "access-0");
    let found = manager.recheck_access_tokens().await;
    assert_eq!(found.renewed, 1);
    assert_eq!(sub.checks.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_recheck_whose_refresh_is_refused_fails() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = linked_for_an_hour(dir.path(), 0);
    link_by_paste(&manager).await;
    *sub.works.lock().unwrap() = Some(false);
    *sub.refresh_outcome.lock().unwrap() =
        Some(ProviderError::ReauthRequired("invalid_grant".into()));
    let found = manager.recheck_access_tokens().await;
    assert_eq!(found.failed, 1);
    assert!(!found.all_working());
}

#[tokio::test]
async fn a_refresh_moves_the_renewals_and_the_epoch_every_process_sees() {
    let dir = tempfile::tempdir().unwrap();
    let (first, sub) = linked_for_an_hour(dir.path(), 0);
    let link = link_by_paste(&first).await;
    let owner = first.owner();
    let other =
        AuthManager::with_identity(Vault::files_at(dir.path()), Arc::new(FakeZid::default()))
            .with_subscription(sub.clone());
    let mut renewals = other.renewals();
    let epoch = first.credential_epoch(&owner);
    assert_eq!(
        first.credential_epoch(&owner),
        epoch,
        "stable while unchanged"
    );
    assert!(!renewals.has_changed().unwrap());

    other.refused(&link.id, "access-0");
    assert_eq!(bearer(&other).await, "access-1");
    assert!(
        renewals.has_changed().unwrap(),
        "the refreshing process tells"
    );
    renewals.mark_unchanged();
    assert_ne!(
        first.credential_epoch(&owner),
        epoch,
        "another process sees it in the vault"
    );
}
