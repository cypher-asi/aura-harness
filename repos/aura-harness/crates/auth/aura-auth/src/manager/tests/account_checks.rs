//! Asking whether each plan account's token works, naming each.

use super::*;
use crate::AccountState;

fn fresh(works: Option<bool>) -> (tempfile::TempDir, AuthManager, Arc<FakeSub>) {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: 3600,
            works: Mutex::new(works),
            ..FakeSub::default()
        },
    );
    (dir, manager, sub)
}

async fn bearer(manager: &AuthManager) -> String {
    manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap()
        .bearer
}

#[tokio::test]
async fn an_account_whose_token_works_is_left_as_it_is() {
    let (_dir, manager, sub) = fresh(Some(true));
    link_by_paste(&manager).await;
    let checks = manager.check_plan_accounts().await;
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].label, "me@example.com");
    assert_eq!(checks[0].state, AccountState::Works);
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_account_whose_token_is_refused_is_refreshed_and_asked_again() {
    let (_dir, manager, sub) = fresh(Some(true));
    link_by_paste(&manager).await;
    sub.refuses.lock().unwrap().insert("access-0".into());
    let checks = manager.check_plan_accounts().await;
    assert_eq!(checks[0].state, AccountState::Refreshed);
    assert_eq!(bearer(&manager).await, "access-1");
}

#[tokio::test]
async fn an_account_refused_even_after_a_refresh_needs_a_sign_in() {
    let (_dir, manager, sub) = fresh(Some(true));
    link_by_paste(&manager).await;
    sub.refuses.lock().unwrap().insert("*".into());
    let checks = manager.check_plan_accounts().await;
    match &checks[0].state {
        AccountState::NeedsSignIn(why) => assert!(why.contains("me@example.com"), "{why}"),
        other => panic!("expected a sign-in, got {other:?}"),
    }
}

#[tokio::test]
async fn a_provider_that_doesnt_say_leaves_the_token_unchecked_and_kept() {
    let (_dir, manager, sub) = fresh(None);
    link_by_paste(&manager).await;
    let checks = manager.check_plan_accounts().await;
    assert!(matches!(checks[0].state, AccountState::Unchecked(_)));
    assert_eq!(bearer(&manager).await, "access-0");
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 0);
}
