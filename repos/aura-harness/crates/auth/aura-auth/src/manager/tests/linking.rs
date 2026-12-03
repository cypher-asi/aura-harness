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
    assert!(!manager.summary().can_use(ProviderKind::Zos));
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
async fn the_summary_carries_the_zos_account_while_signed_in() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(dir.path(), FakeSub::default());
    assert_eq!(manager.summary().zos_account, None, "a guest has none");

    let session = manager.login_zos("alice", "pw").await.unwrap();
    let account = manager.summary().zos_account.expect("signed in");
    assert_eq!(account.zid, "0://alice");
    assert_eq!(account.user_id, "user-alice");
    assert_eq!(account.signed_in_at, session.created_at);

    manager.logout_zos().await.unwrap();
    assert_eq!(manager.summary().zos_account, None, "gone at logout");
}

#[tokio::test]
async fn zos_login_scopes_links_and_move_reassigns() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _) = manager(
        dir.path(),
        FakeSub {
            expires_in: 3600,
            ..FakeSub::default()
        },
    );
    link_by_paste(&manager).await;

    manager.login_zos("alice", "pw").await.unwrap();
    assert!(manager.links().is_empty(), "local links hidden under zOS");
    assert!(matches!(
        manager.inference_credential(ProviderKind::Claude).await,
        Err(ProviderError::NotLinked(ProviderKind::Claude))
    ));
    assert_eq!(manager.move_local_links_to_zos().unwrap(), 1);
    assert_eq!(
        manager.link(ProviderKind::Claude).unwrap().owner,
        Owner::Zos {
            user_id: "user-alice".into()
        }
    );

    manager.logout_zos().await.unwrap();
    assert!(manager.links().is_empty(), "zOS links hidden after logout");
    manager.login_zos("alice", "pw").await.unwrap();
    assert_eq!(manager.links().len(), 1, "same user gets links back");
    manager.logout_zos().await.unwrap();
    manager.login_zos("bob", "pw").await.unwrap();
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
