//! Several accounts of one plan.

use super::*;

/// Sign in to the account `subject` / `email` by paste.
async fn link_account(
    manager: &AuthManager,
    sub: &FakeSub,
    subject: &str,
    email: &str,
) -> LinkedAccount {
    *sub.next_account.lock().unwrap() = Some((subject.into(), email.into()));
    link_by_paste(manager).await
}

fn two_accounts() -> (tempfile::TempDir, AuthManager, Arc<FakeSub>) {
    let dir = tempfile::tempdir().unwrap();
    let (manager, sub) = manager(
        dir.path(),
        FakeSub {
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    (dir, manager, sub)
}

#[tokio::test]
async fn a_second_account_is_added_and_both_sign_requests() {
    let (_dir, manager, sub) = two_accounts();
    let a = link_account(&manager, &sub, "s-a", "a@x.com").await;
    let b = link_account(&manager, &sub, "s-b", "b@x.com").await;
    assert_ne!(a.id, b.id);

    let accounts = manager.accounts(ProviderKind::Claude).await;
    let labels: Vec<&str> = accounts.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(labels, ["a@x.com", "b@x.com"], "in the order linked");
    let signed = manager
        .account_credential(ProviderKind::Claude, &b.id)
        .await
        .unwrap();
    assert_eq!(signed.bearer, "access-b@x.com");
    let first = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap();
    assert_eq!(
        first.bearer, "access-a@x.com",
        "the first account by default"
    );

    let summary = manager.summary();
    assert_eq!(
        summary.subscriptions,
        [ProviderKind::Claude],
        "each provider once"
    );
    assert_eq!(summary.plan_names, ["Claude ×2"]);
    assert_eq!(manager.linked_plans(&Owner::Local), [ProviderKind::Claude]);
}

#[tokio::test]
async fn signing_in_to_a_linked_account_again_keeps_its_id_and_place() {
    let (_dir, manager, sub) = two_accounts();
    let a = link_account(&manager, &sub, "s-a", "a@x.com").await;
    let b = link_account(&manager, &sub, "s-b", "b@x.com").await;
    let again = link_account(&manager, &sub, "s-a", "a@x.com").await;
    assert_eq!(again.id, a.id);
    let ids: Vec<String> = manager
        .links_of(ProviderKind::Claude)
        .into_iter()
        .map(|l| l.id)
        .collect();
    assert_eq!(ids, [a.id, b.id]);
}

#[tokio::test]
async fn unlinking_with_several_accounts_names_one() {
    let (_dir, manager, sub) = two_accounts();
    link_account(&manager, &sub, "s-a", "a@x.com").await;
    let b = link_account(&manager, &sub, "s-b", "b@x.com").await;
    link_account(&manager, &sub, "s-c", "c@x.com").await;

    let err = manager
        .unlink(ProviderKind::Claude, None)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("a@x.com, b@x.com, c@x.com"),
        "{err}"
    );

    let removed = manager
        .unlink(ProviderKind::Claude, Some("B@x.com"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(removed.id, b.id, "by email, any case");
    let removed = manager
        .unlink(ProviderKind::Claude, Some("2"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(removed.label, "c@x.com", "by place");
    assert!(manager
        .unlink(ProviderKind::Claude, Some("nobody@x.com"))
        .await
        .unwrap()
        .is_none());
    let last = manager.unlink(ProviderKind::Claude, None).await.unwrap();
    assert_eq!(last.unwrap().label, "a@x.com", "the only one needs no name");
}

#[tokio::test]
async fn a_refused_account_token_is_refreshed_before_it_is_sent_again() {
    let (_dir, manager, sub) = two_accounts();
    link_account(&manager, &sub, "s-a", "a@x.com").await;
    let b = link_account(&manager, &sub, "s-b", "b@x.com").await;
    manager.refused(&b.id, "access-b@x.com");
    let signed = manager
        .account_credential(ProviderKind::Claude, &b.id)
        .await
        .unwrap();
    assert_eq!(signed.bearer, "access-1", "refreshed");
    assert_eq!(sub.refreshes.load(Ordering::SeqCst), 1, "only b refreshed");
    let other = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap();
    assert_eq!(other.bearer, "access-a@x.com");
}

#[tokio::test]
async fn an_account_that_needs_a_new_sign_in_is_left_out() {
    let (_dir, manager, sub) = two_accounts();
    let mut a = link_account(&manager, &sub, "s-a", "a@x.com").await;
    link_account(&manager, &sub, "s-b", "b@x.com").await;
    a.status = aura_core_auth::LinkStatus::ReauthRequired {
        reason: "revoked".into(),
    };
    manager.vault().update_link(&a).unwrap();
    let labels: Vec<String> = manager
        .accounts(ProviderKind::Claude)
        .await
        .into_iter()
        .map(|a| a.label)
        .collect();
    assert_eq!(labels, ["b@x.com"]);
    let signed = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap();
    assert_eq!(signed.bearer, "access-b@x.com", "the first usable account");
    assert!(manager
        .account_credential(ProviderKind::Claude, &a.id)
        .await
        .is_err());

    let pending = manager
        .begin_link(ProviderKind::Claude, LinkMode::Paste)
        .await
        .unwrap();
    assert!(
        pending.request.login_hint.as_deref() == Some("a@x.com"),
        "the sign-in suggests the account that needs it"
    );
}

#[tokio::test]
async fn the_summary_lists_every_plan_with_its_details_and_no_token() {
    let (_dir, manager, sub) = two_accounts();
    let a = link_account(&manager, &sub, "s-a", "ada@lovelace.org").await;
    let b = link_account(&manager, &sub, "s-b", "bo@x.com").await;

    let links = manager.summary().links;
    let shown: Vec<(&str, Option<&str>)> = links
        .iter()
        .map(|l| (l.label.as_str(), l.token_tail.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            ("ada@lovelace.org", Some(".org")),
            ("bo@x.com", Some(".com"))
        ],
        "both accounts, in link order, each with its own tail"
    );
    assert_eq!(links[0].id, a.id);
    assert_eq!(links[1].id, b.id);
    assert!(links.iter().all(|l| l.created_at <= chrono::Utc::now()));
    let printed = format!("{links:?}");
    assert!(
        !printed.contains("access-ada") && !printed.contains("access-bo"),
        "no access token in the summary: {printed}"
    );
}

#[tokio::test]
async fn a_plan_that_needs_a_new_sign_in_stays_in_the_summarys_links() {
    let (_dir, manager, sub) = two_accounts();
    let mut a = link_account(&manager, &sub, "s-a", "a@x.com").await;
    a.status = aura_core_auth::LinkStatus::ReauthRequired {
        reason: "revoked".into(),
    };
    manager.vault().update_link(&a).unwrap();
    let summary = manager.summary();
    assert!(summary.plan_names.is_empty(), "not usable");
    assert_eq!(summary.links.len(), 1, "still shown, to sign in again");
}

#[tokio::test]
async fn a_refresh_updates_the_token_tail() {
    let (_dir, manager, sub) = two_accounts();
    let a = link_account(&manager, &sub, "s-a", "a@example.com").await;
    assert_eq!(a.token_tail.as_deref(), Some(".com"));
    manager.refused(&a.id, "access-a@example.com");
    let signed = manager
        .account_credential(ProviderKind::Claude, &a.id)
        .await
        .unwrap();
    assert_eq!(signed.bearer, "access-1", "refreshed");
    let kept = manager.vault().link_by_id(&Owner::Local, &a.id).unwrap();
    assert_eq!(
        kept.token_tail, None,
        "the tail follows the new token, too short to keep one"
    );
}
