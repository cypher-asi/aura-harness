use super::*;

#[tokio::test]
async fn paste_link_is_owned_by_local_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(
        dir.path(),
        FakeSub {
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    let link = link_by_paste(&manager).await;
    assert_eq!(link.owner, Owner::Local);
    assert_eq!(link.label, "me@example.com");
    assert!(manager.summary().can_use(ProviderKind::Claude));
    assert!(!manager.summary().can_use(ProviderKind::Zid));
    let credential = manager
        .inference_credential(ProviderKind::Claude)
        .await
        .unwrap();
    assert_eq!(credential.bearer, "access-0");
}

#[tokio::test]
async fn browser_link_uses_loopback_callback() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(
        dir.path(),
        FakeSub {
            loopback: true,
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    let pending = manager
        .begin_link(ProviderKind::Claude, LinkMode::Browser)
        .await
        .unwrap();
    assert!(!pending.needs_paste());
    let redirect = pending
        .url()
        .split("redirect_uri=")
        .nth(1)
        .unwrap()
        .to_string();
    assert!(redirect.starts_with("http://127.0.0.1:"));
    let callback = format!("{redirect}?state={}&code=good", url_state(pending.url()));
    let (link, status) = tokio::join!(manager.finish_link(pending, None), async {
        reqwest::get(&callback).await.unwrap().status().as_u16()
    });
    assert_eq!(status, 200);
    assert_eq!(link.unwrap().provider, ProviderKind::Claude);
}

#[tokio::test]
async fn browser_with_paste_uses_one_attempt_and_checks_state() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(
        dir.path(),
        FakeSub {
            loopback: true,
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    let begin = || manager.begin_link(ProviderKind::Claude, LinkMode::Browser);
    let (tx, rx) = tokio::sync::oneshot::channel();
    drop(tx);
    assert!(manager
        .finish_browser_with_paste(begin().await.unwrap(), rx)
        .await
        .unwrap()
        .is_none());
    let (tx, rx) = tokio::sync::oneshot::channel();
    tx.send("good#wrong".to_string()).unwrap();
    assert!(manager
        .finish_browser_with_paste(begin().await.unwrap(), rx)
        .await
        .is_err());
    assert!(manager.links().is_empty());

    let (tx, rx) = tokio::sync::oneshot::channel();
    tx.send("good".to_string()).unwrap();
    let linked = manager
        .finish_browser_with_paste(begin().await.unwrap(), rx)
        .await
        .unwrap()
        .unwrap();
    let pending = begin().await.unwrap();
    let redirect = pending.url().split_once("redirect_uri=").unwrap().1;
    let url = format!("{redirect}?code=good&state={}", url_state(pending.url()));
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (result, response) = tokio::join!(
        manager.finish_browser_with_paste(pending, rx),
        reqwest::get(url)
    );
    assert!(response.unwrap().status().is_success());
    assert_eq!(result.unwrap().unwrap().id, linked.id);
    assert!(tx.send("late".to_string()).is_err());
}

#[tokio::test]
async fn the_summary_carries_the_zid_account_while_signed_in() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(dir.path(), FakeSub::default());
    assert_eq!(manager.summary().zid_account, None, "a guest has none");

    let session = manager.login_zid("alice", "pw").await.unwrap();
    let account = manager.summary().zid_account.expect("signed in");
    assert_eq!(account.email, "alice");
    assert_eq!(account.identity_id, "user-alice");
    assert_eq!(account.signed_in_at, session.created_at);

    manager.logout_zid().await.unwrap();
    assert_eq!(manager.summary().zid_account, None, "gone at logout");
}

#[tokio::test]
async fn zid_login_scopes_links_and_move_reassigns() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(
        dir.path(),
        FakeSub {
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    link_by_paste(&manager).await;

    manager.login_zid("alice", "pw").await.unwrap();
    assert!(manager.links().is_empty(), "local links hidden under ZID");
    assert!(matches!(
        manager.inference_credential(ProviderKind::Claude).await,
        Err(ProviderError::NotLinked(ProviderKind::Claude))
    ));
    assert_eq!(manager.move_local_links_to_zid().unwrap(), 1);
    assert_eq!(
        manager.link(ProviderKind::Claude).unwrap().owner,
        Owner::Zid {
            user_id: "user-alice".into()
        }
    );

    manager.logout_zid().await.unwrap();
    assert!(manager.links().is_empty(), "ZID links hidden after logout");
    manager.login_zid("alice", "pw").await.unwrap();
    assert_eq!(manager.links().len(), 1, "same user gets links back");
    manager.logout_zid().await.unwrap();
    manager.login_zid("bob", "pw").await.unwrap();
    assert!(manager.links().is_empty(), "other user never sees them");
}

#[tokio::test]
async fn device_paste_polls_instead_of_asking_for_a_code() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(
        dir.path(),
        FakeSub {
            device: true,
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    let pending = manager
        .begin_link(ProviderKind::Claude, LinkMode::Paste)
        .await
        .unwrap();
    assert!(!pending.needs_paste());
    assert_eq!(pending.user_code(), Some("ABCD-EFGH"));
    assert!(pending.url().contains("/device"));
    let link = manager.finish_link(pending, None).await.unwrap();
    assert_eq!(link.label, "me@example.com");
    assert!(manager.summary().can_use(ProviderKind::Claude));
}
