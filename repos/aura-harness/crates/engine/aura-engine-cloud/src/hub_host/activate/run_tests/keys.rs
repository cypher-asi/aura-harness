//! The hub's own key: a mint boxd refuses, a hand-minted key, and an old
//! key that won't go.

use super::*;

#[tokio::test]
async fn a_refused_mint_says_how_to_mint_by_hand() {
    let harness = Harness::new().await;
    harness.fake.refuse("CreateApiKey");
    let err = harness.run_minting().await.expect_err("refused");
    assert!(matches!(err, ActivationError::MintRefused { .. }), "{err}");
    let text = err.to_string();
    assert!(text.contains("--hub-key-stdin"), "{text}");
    assert!(text.contains(&hub_key_name(INSTALL)), "{text}");
    assert!(text.contains("`org`-kind"), "{text}");
    assert!(handed_over(&harness).is_none());
}

#[tokio::test]
async fn a_hand_minted_org_key_is_fenced_and_handed_over() {
    let harness = Harness::new().await;
    let raw = harness
        .fake
        .add_api_key(&hub_key_name(INSTALL), ApiKeyKind::Org, true);
    let done = harness
        .run(HubKey::Given(aura_config::BoxdApiKey::new(raw.clone())))
        .await
        .expect("activated");
    assert_eq!(done.key, KeyHandedOver::Given);
    assert_eq!(handed_over(&harness).as_deref(), Some(raw.as_str()));
    assert!(harness.fake.calls_matching("CreateApiKey").is_empty());
    assert!(harness.fake.calls_matching("DeleteApiKey").is_empty());
    assert!(harness.fake.calls_matching("ListApiKeys").is_empty());
    for call in harness.fake.calls() {
        assert!(!call.contains(&raw), "{call}");
    }
}

#[tokio::test]
async fn a_hand_minted_member_key_is_refused_and_kept() {
    let harness = Harness::new().await;
    let raw = harness
        .fake
        .add_api_key("my-own-key", ApiKeyKind::Member, true);
    let err = harness
        .run(HubKey::Given(aura_config::BoxdApiKey::new(raw)))
        .await
        .expect_err("breach");
    assert!(
        matches!(err, ActivationError::FenceBreached { .. }),
        "{err}"
    );
    assert_eq!(harness.fake.api_keys().len(), 1, "the user's key stays");
    assert!(handed_over(&harness).is_none());
}

#[tokio::test]
async fn an_old_key_that_wont_delete_is_a_warning_not_a_failure() {
    let harness = Harness::new().await;
    harness.run_minting().await.expect("first");
    harness.fake.refuse("DeleteApiKey");
    let second = harness.run_minting().await.expect("second");
    assert_eq!(second.warnings.len(), 1, "{:?}", second.warnings);
    assert!(second.warnings[0].contains("wasn't deleted"));
    assert!(matches!(
        second.key,
        KeyHandedOver::Minted { replaced: 0, .. }
    ));
}

#[tokio::test]
async fn the_hub_learns_its_machines_name_with_its_key() {
    let harness = Harness::new().await;
    harness.run_minting().await.expect("activated");
    let told = harness
        .on_hub()
        .into_iter()
        .find(|(command, _)| *command == hub_machine_file_script())
        .and_then(|(_, stdin)| stdin);
    assert_eq!(told.as_deref(), Some(format!("{HUB1}\n").as_bytes()));
}
