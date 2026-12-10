use super::*;
use aura_core_auth::{LinkStatus, ZidSession};
use chrono::Utc;

fn link(id: &str, owner: Owner, provider: ProviderKind) -> LinkedAccount {
    account(id, owner, provider, "sub")
}

fn account(id: &str, owner: Owner, provider: ProviderKind, subject: &str) -> LinkedAccount {
    LinkedAccount {
        id: id.into(),
        provider,
        owner,
        subject: subject.into(),
        label: format!("{subject}@b.c"),
        client_id: "client".into(),
        plan_enabled: true,
        expires_at: Utc::now(),
        created_at: Utc::now(),
        status: LinkStatus::Active,
        plan: None,
        token_tail: None,
    }
}

fn tokens(access: &str) -> OAuthTokens {
    OAuthTokens {
        access_token: access.into(),
        refresh_token: Some("r".into()),
        id_token: None,
        scope: String::new(),
        expires_at: Utc::now(),
        issued_at: None,
    }
}

fn zid(user: &str) -> Owner {
    Owner::Zid {
        user_id: user.into(),
    }
}

/// A stored zID session for `identity`, as the vault writes it.
fn session_json(identity: &str) -> String {
    serde_json::to_string(&ZidSession {
        access_token: "jwt".into(),
        refresh_token: "rt".into(),
        session_id: "s".into(),
        machine_id: "m".into(),
        identity_id: identity.into(),
        email: "a@b.c".into(),
        expires_at: Utc::now(),
        created_at: Utc::now(),
    })
    .unwrap()
}

#[test]
fn the_old_zos_session_is_never_read_and_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("credentials.json");
    std::fs::write(
            &old,
            r#"{"access_token":"jwt","user_id":"u","display_name":"n","primary_zid":"z","created_at":"2025-01-01T00:00:00Z"}"#,
        )
        .unwrap();
    let vault = Vault::files_at(dir.path());
    assert!(vault.zid_session().is_none(), "a zOS session is no sign-in");
    vault.forget_zos_session();
    assert!(!old.exists());
}

#[test]
fn the_zid_session_is_saved_read_and_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let session: ZidSession = serde_json::from_str(&session_json("id-1")).unwrap();
    vault.save_zid_session(&session).unwrap();
    let other_process = Vault::files_at(dir.path());
    assert_eq!(other_process.zid_session().unwrap().identity_id, "id-1");
    assert_eq!(
        other_process
            .read_zid_session_now()
            .unwrap()
            .unwrap()
            .refresh_token,
        "rt"
    );
    vault.clear_zid_session().unwrap();
    assert!(vault.zid_session().is_none());
    assert!(Vault::files_at(dir.path()).zid_session().is_none());
}

#[test]
fn the_zid_session_is_kept_for_a_while_then_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let session: ZidSession = serde_json::from_str(&session_json("u")).unwrap();
    Vault::files_at(dir.path())
        .save_zid_session(&session)
        .unwrap();
    assert!(vault.zid_session().is_some());
    Vault::files_at(dir.path()).clear_zid_session().unwrap();
    assert!(vault.zid_session().is_some(), "kept, not read again");
    vault.kept().zid.as_mut().unwrap().0 -= ZID_SESSION_TTL;
    assert!(vault.zid_session().is_none(), "read again once stale");
}

#[test]
fn links_owned_by_a_zos_user_are_dropped_and_the_rest_kept() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    vault
        .put_link(
            &link("mine", Owner::Local, ProviderKind::Claude),
            &tokens("a"),
        )
        .unwrap();
    let index = dir.path().join("auth").join("index.json");
    let mut raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&index).unwrap()).unwrap();
    let mut zos = raw["links"][0].clone();
    zos["id"] = "theirs".into();
    zos["owner"] = serde_json::json!({ "kind": "zos", "user_id": "u" });
    raw["links"].as_array_mut().unwrap().push(zos);
    std::fs::write(&index, raw.to_string()).unwrap();

    let links = vault.links_for(&Owner::Local);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].id, "mine");
    vault
        .put_link(&link("next", zid("u"), ProviderKind::Chatgpt), &tokens("b"))
        .unwrap();
    let kept = std::fs::read_to_string(&index).unwrap();
    assert!(!kept.contains("theirs"), "{kept}");
}

#[test]
fn tokens_are_read_again_when_the_index_has_another_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let l = link("l1", Owner::Local, ProviderKind::Claude);
    vault.put_link(&l, &tokens("a1")).unwrap();
    let other_process = Vault::files_at(dir.path());
    let rotated = tokens("a2");
    other_process.save_tokens(&l, &rotated).unwrap();
    assert_eq!(vault.tokens(&l).unwrap().access_token, "a1");
    let refreshed = LinkedAccount {
        expires_at: rotated.expires_at,
        ..l
    };
    assert_eq!(vault.tokens(&refreshed).unwrap().access_token, "a2");
}

#[test]
fn links_are_scoped_by_owner_and_replaced_per_account() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let first = link("l1", zid("u"), ProviderKind::Chatgpt);
    vault.put_link(&first, &tokens("a1")).unwrap();
    vault
        .put_link(
            &link("l2", Owner::Local, ProviderKind::Chatgpt),
            &tokens("a2"),
        )
        .unwrap();
    assert_eq!(vault.links_for(&zid("u")).len(), 1);
    assert_eq!(vault.links_for(&Owner::Local).len(), 1);
    assert!(vault.links_for(&zid("other")).is_empty());

    let second = link("l3", zid("u"), ProviderKind::Chatgpt);
    vault.put_link(&second, &tokens("a3")).unwrap();
    assert_eq!(
        vault.link(&zid("u"), ProviderKind::Chatgpt).unwrap().id,
        "l3"
    );
    assert!(
        vault.tokens(&first).is_none(),
        "replaced link secret removed"
    );
    assert_eq!(vault.tokens(&second).unwrap().access_token, "a3");
}

#[test]
fn several_accounts_of_a_plan_stay_linked_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let put = |l: &LinkedAccount| vault.put_link(l, &tokens(&l.id)).unwrap();
    put(&account("a", zid("u"), ProviderKind::Claude, "alice"));
    put(&account("b", zid("u"), ProviderKind::Claude, "bob"));
    put(&account("c", zid("u"), ProviderKind::Claude, "carol"));
    let ids = |v: &Vault| -> Vec<String> {
        v.links_of(&zid("u"), ProviderKind::Claude)
            .into_iter()
            .map(|l| l.id)
            .collect()
    };
    assert_eq!(ids(&vault), ["a", "b", "c"]);

    // Signing in to bob again replaces bob's link in its place.
    let again = account("b2", zid("u"), ProviderKind::Claude, "bob");
    put(&again);
    assert_eq!(ids(&vault), ["a", "b2", "c"]);
    assert!(vault.link_by_id(&zid("u"), "b").is_none());
    assert_eq!(vault.tokens(&again).unwrap().access_token, "b2");

    // A link that needs a new sign-in is passed over for the first usable one.
    let mut stale = vault.link_by_id(&zid("u"), "a").unwrap();
    stale.status = LinkStatus::ReauthRequired {
        reason: "revoked".into(),
    };
    vault.update_link(&stale).unwrap();
    assert_eq!(
        vault.link(&zid("u"), ProviderKind::Claude).unwrap().id,
        "b2"
    );
}

#[test]
fn a_provider_with_one_account_replaces_its_link_on_another_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let first = account("k1", Owner::Local, ProviderKind::OpenRouter, "one");
    vault.put_link(&first, &tokens("a")).unwrap();
    let second = account("k2", Owner::Local, ProviderKind::OpenRouter, "two");
    vault.put_link(&second, &tokens("b")).unwrap();
    let links = vault.links_of(&Owner::Local, ProviderKind::OpenRouter);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].id, "k2");
    assert!(vault.tokens(&first).is_none());
}

#[cfg(unix)]
#[test]
fn secrets_are_private_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let l = link("l1", Owner::Local, ProviderKind::Claude);
    vault.put_link(&l, &tokens("secret")).unwrap();
    let secret = dir.path().join("auth/secrets/l1.json");
    let mode = std::fs::metadata(&secret).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let index = std::fs::read_to_string(dir.path().join("auth/index.json")).unwrap();
    assert!(!index.contains("secret"), "index must not hold tokens");
    let bytes = std::fs::read(&secret).unwrap();
    assert!(
        !String::from_utf8_lossy(&bytes).contains("secret"),
        "the token file is sealed"
    );
    assert_eq!(vault.tokens(&l).unwrap().access_token, "secret");
}

#[test]
fn a_plain_token_file_from_before_still_signs_in_and_is_sealed() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let l = link("l1", Owner::Local, ProviderKind::Claude);
    vault.put_link(&l, &tokens("first")).unwrap();
    // A token file written before sealing, plain.
    let secret = dir.path().join("auth/secrets/l1.json");
    let plain = serde_json::to_string(&tokens("plain-old")).unwrap();
    std::fs::write(&secret, &plain).unwrap();
    let fresh = Vault::files_at(dir.path());
    assert_eq!(fresh.tokens(&l).unwrap().access_token, "plain-old");
    let bytes = std::fs::read(&secret).unwrap();
    assert!(
        !String::from_utf8_lossy(&bytes).contains("plain-old"),
        "migrated"
    );
    assert_eq!(
        Vault::files_at(dir.path()).tokens(&l).unwrap().access_token,
        "plain-old"
    );
}

#[test]
fn move_links_keeps_existing_target_links() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    vault
        .put_link(
            &link("local-gpt", Owner::Local, ProviderKind::Chatgpt),
            &tokens("a"),
        )
        .unwrap();
    vault
        .put_link(
            &link("local-claude", Owner::Local, ProviderKind::Claude),
            &tokens("b"),
        )
        .unwrap();
    vault
        .put_link(
            &link("zid-claude", zid("u"), ProviderKind::Claude),
            &tokens("c"),
        )
        .unwrap();
    assert_eq!(vault.move_links(&Owner::Local, &zid("u")).unwrap(), 1);
    assert!(vault.links_for(&Owner::Local).is_empty());
    let mine = vault.links_for(&zid("u"));
    assert_eq!(mine.len(), 2);
    assert_eq!(
        vault.link(&zid("u"), ProviderKind::Claude).unwrap().id,
        "zid-claude"
    );
}

#[test]
fn move_links_adds_another_account_of_the_same_plan() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let put = |l: &LinkedAccount| vault.put_link(l, &tokens(&l.id)).unwrap();
    put(&account("mine", zid("u"), ProviderKind::Claude, "alice"));
    put(&account("local", Owner::Local, ProviderKind::Claude, "bob"));
    assert_eq!(vault.move_links(&Owner::Local, &zid("u")).unwrap(), 1);
    let ids: Vec<String> = vault
        .links_of(&zid("u"), ProviderKind::Claude)
        .into_iter()
        .map(|l| l.id)
        .collect();
    assert_eq!(ids, ["mine", "local"]);
}

#[test]
fn issued_clients_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::files_at(dir.path());
    let owner = Owner::Local;
    assert!(vault.issued_client(ProviderKind::Chatgpt, &owner).is_none());
    vault
        .set_issued_client(ProviderKind::Chatgpt, &owner, Some("issued"))
        .unwrap();
    assert_eq!(
        vault
            .issued_client(ProviderKind::Chatgpt, &owner)
            .as_deref(),
        Some("issued")
    );
    vault
        .set_issued_client(ProviderKind::Chatgpt, &owner, None)
        .unwrap();
    assert!(vault.issued_client(ProviderKind::Chatgpt, &owner).is_none());
}

mod keyring;
