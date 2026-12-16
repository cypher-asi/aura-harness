use super::*;

#[test]
fn gate_is_listed_first() {
    let (selection, _) = selection(None);
    let options = selection.options();
    assert_eq!(options[0].id, GATE_MODEL_ID);
    assert_eq!(options[0].label, "Gate");
    assert!(options[0].available);
}

#[test]
fn the_status_line_gets_gates_pick() {
    let claude = signed_in(None, &[ProviderKind::Claude]);
    let (gate, _) = selection_on(claude, GATE_MODEL_ID);
    let aura_ui::UiCommand::SetModels { current, route, .. } = gate.ui_command() else {
        panic!("expected SetModels");
    };
    assert_eq!(current, GATE_MODEL_ID);
    assert_eq!(route.as_deref(), Some("claude-sonnet-4-6 (claude plan)"));

    let (pinned, _) = selection(None);
    let aura_ui::UiCommand::SetModels { route, .. } = pinned.ui_command() else {
        panic!("expected SetModels");
    };
    assert_eq!(route, None);
}

#[test]
fn ready_installed_model_has_no_hint() {
    let (mut selection, _) = selection(None);
    assert_eq!(selection.local_hint(), None);
    selection.local_status = LocalServerStatus::Unreachable;
    assert!(selection
        .local_hint()
        .is_some_and(|hint| hint.contains("ollama pull qwen3:4b")));
}

#[test]
fn cloud_model_has_no_local_hint_when_ollama_is_down() {
    let (mut selection, mut config) = selection(Some("alice"));
    selection
        .select(&mut config, "aura-claude-sonnet-4-6")
        .expect("signed-in cloud model");
    selection.local_status = LocalServerStatus::Unreachable;
    assert_eq!(selection.local_hint(), None);
}

#[test]
fn options_include_unlisted_current_model() {
    let (mut selection, mut config) = selection(None);
    selection
        .select(&mut config, "local/phi4-mini")
        .expect("local models need no login");
    let options = selection.options();
    let entry = options
        .iter()
        .find(|o| o.id == "local/phi4-mini")
        .expect("current model listed");
    assert!(entry.local);
    assert!(!entry.installed);
}

#[test]
fn the_ui_gets_the_zid_account_of_the_session() {
    let signed_in_at = chrono::DateTime::from_timestamp_millis(1_750_000_000_000).unwrap();
    let auth = AuthSummary {
        zid_account: Some(aura_auth::ZidAccount {
            email: "alice@example.com".to_string(),
            identity_id: "user-1".to_string(),
            signed_in_at,
        }),
        ..signed_in(Some("alice"), &[])
    };
    let (selection, _) = selection_on(auth, LOCAL);
    let aura_ui::UiCommand::SetModels { user, account, .. } = selection.ui_command() else {
        panic!("expected SetModels");
    };
    assert_eq!(user.as_deref(), Some("alice"));
    assert_eq!(
        account,
        Some(aura_ui::events::ZidAccountView {
            email: "alice@example.com".to_string(),
            identity_id: "user-1".to_string(),
            signed_in_at_ms: 1_750_000_000_000,
        })
    );
}

#[test]
fn a_sign_in_without_a_session_sends_no_account() {
    // A guest, and a router token from the environment, which names a
    // user but has no session behind it.
    for user in [None, Some("AURA_GATEWAY_JWT")] {
        let (selection, _) = selection(user);
        let aura_ui::UiCommand::SetModels { account, .. } = selection.ui_command() else {
            panic!("expected SetModels");
        };
        assert_eq!(account, None, "{user:?}");
    }
}

/// A Claude link of `email`, linked at 2025-06-15 15:06:40 UTC.
fn claude_link(email: &str, tail: Option<&str>) -> aura_core_auth::LinkedAccount {
    let at = chrono::DateTime::from_timestamp_millis(1_750_000_000_000).unwrap();
    aura_core_auth::LinkedAccount {
        id: format!("link-{email}"),
        provider: ProviderKind::Claude,
        owner: aura_core_auth::Owner::Local,
        subject: email.to_string(),
        label: email.to_string(),
        client_id: "client".to_string(),
        plan_enabled: true,
        expires_at: at,
        created_at: at,
        status: aura_core_auth::LinkStatus::Active,
        plan: Some("Max 20x".to_string()),
        token_tail: tail.map(str::to_string),
    }
}

#[test]
fn the_ui_gets_each_linked_plans_details() {
    let mut old = claude_link("", None);
    old.plan = None;
    old.status = aura_core_auth::LinkStatus::ReauthRequired {
        reason: "revoked".to_string(),
    };
    let auth = AuthSummary {
        links: vec![claude_link("ada@x.com", Some("abcd")), old],
        ..signed_in(None, &[ProviderKind::Claude])
    };
    let (selection, _) = selection_on(auth, LOCAL);
    let aura_ui::UiCommand::SetModels { linked, .. } = selection.ui_command() else {
        panic!("expected SetModels");
    };
    assert_eq!(
        linked[0],
        aura_ui::events::LinkedPlanView {
            id: "link-ada@x.com".to_string(),
            provider_id: "claude".to_string(),
            provider: "Claude".to_string(),
            email: Some("ada@x.com".to_string()),
            tier: Some("Max 20x".to_string()),
            token_tail: Some("abcd".to_string()),
            linked_at_ms: 1_750_000_000_000,
            status: aura_ui::events::LinkedPlanStatus::Active,
        }
    );
    let old = &linked[1];
    assert_eq!(
        (&old.email, &old.tier, &old.token_tail),
        (&None, &None, &None),
        "what a link lacks stays unknown"
    );
    assert_eq!(
        old.status,
        aura_ui::events::LinkedPlanStatus::NeedsSignIn {
            reason: "revoked".to_string()
        }
    );
}
