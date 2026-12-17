#[cfg(target_os = "linux")]
mod local_node;
mod plans;

use super::*;
use crate::cloud_hubs::{boxd::Capture, fake::FakeBoxd, MemoryMakings};
use std::sync::Arc;

fn tenant() -> aura_db::Tenant {
    aura_db::Tenant {
        org_id: aura_db::Uuid::nil(),
        user_id: aura_db::Uuid::nil(),
    }
}

struct Fixture {
    boxd: FakeBoxd,
    hubs: CloudHubs,
    account: Account,
    image: BuildSnapshot,
    slot: NewHubVm,
}

impl Fixture {
    fn new() -> Self {
        let boxd = FakeBoxd::new();
        let hubs = CloudHubs {
            slots: None,
            releases: None,
            recovery: Default::default(),
            vm_accounts: Default::default(),
            coordinator_slots: false,
            boxd: Arc::new(boxd.clone()),
            makings: Arc::new(MemoryMakings::default()),
            launches: Arc::new(crate::launches::MakingsLaunches::new(Arc::new(
                MemoryMakings::default(),
            ))),
            api_origin: "https://test.invalid".into(),
            clock: Arc::new(|| 0),
            budget: Duration::from_secs(5),
        };
        let account = Account::new("tenant".into(), "subject");
        let image = BuildSnapshot {
            build: "a".repeat(16),
            commit: "b".repeat(40),
            sha256: "c".repeat(64),
            snapshot: Capture {
                id: "pin-123".into(),
                name: "friendly-name".into(),
                version: 1,
            },
        };
        boxd.state()
            .captures
            .insert(image.snapshot.id.clone(), image.snapshot.clone());
        let slot = account.slot(&"d".repeat(64), "desktop", &image).unwrap();
        boxd.state().claim_reply = Some(json!({"node_id":slot.name,"build":image.build,"port":8080,"protocol":2,"sealed":0,"unexpected":"guest"}).to_string());
        Self {
            boxd,
            hubs,
            account,
            image,
            slot,
        }
    }
    async fn restore(&self) -> Result<Value, Error> {
        ready(&self.hubs, &self.image).await?;
        restore(
            &self.hubs,
            &self.slot,
            &self.image,
            &self.account,
            tenant(),
            &mut Diagnostic::default(),
        )
        .await
    }
    async fn destroy(&self) -> Result<Value, Error> {
        lifecycle(
            &self.hubs,
            tenant(),
            &self.account,
            Request::Destroy {
                name: self.account.name.clone(),
            },
            &mut Diagnostic::default(),
        )
        .await
    }
}

#[tokio::test]
async fn restore_rechecks_exact_capture_then_verifies_and_claims_by_id() {
    let f = Fixture::new();
    let result = f.restore().await.unwrap();
    let calls = f.boxd.calls();
    assert_eq!(
        &calls[7..],
        &[
            "SetProxyPort fake:1",
            "SetBotProtection fake:1",
            "RetainClaimed fake:1"
        ]
    );
    assert_eq!(calls[0], "GetSnapshot pin-123");
    assert_eq!(calls[1], format!("BuildMachine {} pin-123", f.slot.name));
    assert_eq!(calls[2], "GetSnapshot pin-123");
    assert!(calls[4].starts_with("Exec fake:1 "));
    assert!(calls[4].contains(&format!(
        "'{}  /usr/local/bin/aura' | sha256sum -c",
        f.image.sha256
    )));
    assert!(calls[6].starts_with("Exec fake:1 ") && calls[6].ends_with("node claim --stdin"));
    let input: Value = serde_json::from_slice(&f.boxd.state().stdins[0].1).unwrap();
    assert_eq!(input["owner"], f.account.owner);
    assert_eq!(input["node_token"], result["node_token"]);
    assert!(input.get("plans").is_none());
    assert!(result["claimed"].get("unexpected").is_none());
}

#[tokio::test]
async fn proxy_failure_rolls_back_the_claimed_instance_before_retention() {
    for (op, stage) in [
        ("SetProxyPort", "proxy_port"),
        ("SetBotProtection", "proxy_challenge"),
    ] {
        let f = Fixture::new();
        f.boxd
            .fail_next(op, crate::cloud_hubs::BoxdError::PermissionDenied { op });
        let mut diagnostic = Diagnostic::default();
        let result = launch(
            &f.hubs,
            tenant(),
            &f.account,
            f.slot,
            &f.image,
            &mut diagnostic,
        )
        .await;
        assert!(matches!(result, Err(Error::Fleet)));
        assert_eq!(diagnostic.stage, stage);
        assert_eq!(diagnostic.cleanup, "destroy_confirmed");
        let calls = f.boxd.calls();
        assert_eq!(calls[calls.len() - 2], format!("{op} fake:1"));
        assert_eq!(calls.last().unwrap(), "DestroyVm fake:1");
        assert!(!calls.iter().any(|call| call.starts_with("RetainClaimed")));
        assert!(f.boxd.state().machines.is_empty());
        assert!(f.hubs.makings.account_vm(tenant()).await.unwrap().is_none());
    }
}

#[tokio::test]
async fn failed_digest_destroys_only_new_instance_without_claim_or_fallback() {
    let f = Fixture::new();
    f.boxd.state().digest_failure = true;
    assert!(matches!(f.restore().await, Err(Error::Fleet)));
    let calls = f.boxd.calls();
    assert!(calls[4].starts_with("Exec fake:1 ") && calls[4].contains("sha256sum -c"));
    assert_eq!(&calls[5..], &["DestroyVm fake:1"]);
    assert!(f.boxd.state().machines.is_empty());
}

#[tokio::test]
async fn mismatched_capture_is_not_restored() {
    let mut f = Fixture::new();
    f.image.snapshot.name.push_str("-replaced");
    assert!(matches!(f.restore().await, Err(Error::NoRelease)));
    assert_eq!(f.boxd.calls(), ["GetSnapshot pin-123"]);
}

#[tokio::test]
async fn duplicate_install_cannot_adopt_or_delete_first_machine() {
    let f = Fixture::new();
    f.restore().await.unwrap();
    let second = f.account.slot(&"e".repeat(64), "laptop", &f.image).unwrap();
    let before = f.boxd.calls().len();
    assert!(restore(
        &f.hubs,
        &second,
        &f.image,
        &f.account,
        tenant(),
        &mut Diagnostic::default()
    )
    .await
    .is_err());
    assert_eq!(
        &f.boxd.calls()[before..],
        &[format!("BuildMachine {} pin-123", f.slot.name)]
    );
    assert_eq!(f.boxd.state().machines[&f.slot.name].labels, f.slot.labels);
}

#[tokio::test]
async fn destroy_requires_matching_owner_and_deletes_by_instance_id() {
    let f = Fixture::new();
    f.restore().await.unwrap();
    let set_owner = |owner: &str| {
        f.boxd
            .state()
            .machines
            .get_mut(&f.slot.name)
            .unwrap()
            .labels
            .insert("aura.owner".into(), owner.into());
    };
    set_owner("other");
    assert!(matches!(f.destroy().await, Err(Error::Fleet)));
    assert!(f.boxd.state().machines.contains_key(&f.slot.name));
    set_owner(&f.account.owner);
    assert_eq!(f.destroy().await.unwrap(), json!({"machines":[]}));
    assert_eq!(f.boxd.calls().last().unwrap(), "DestroyVm fake:1");
    assert!(f.boxd.state().machines.is_empty());
}

#[test]
fn bootstrap_rejects_untrusted_slot_and_snapshot_inputs() {
    let f = Fixture::new();
    assert!(f.account.slot("not-a-digest", "desktop", &f.image).is_err());
    assert!(f
        .account
        .slot(&"d".repeat(64), "../other", &f.image)
        .is_err());
    assert!(serde_json::from_value::<Request>(json!({"action":"bootstrap","agent":"d".repeat(64),"install":"desktop","name":f.slot.name,"owner":f.account.owner,"sha256":f.image.sha256,"snapshot":"untrusted"})).is_err());
}

#[tokio::test]
async fn uncertain_creation_or_destroy_keeps_the_exact_generation_reserved() {
    for lose_receipt in [true, false] {
        let f = Fixture::new();
        f.boxd.state().lose_create_reply = lose_receipt;
        if !lose_receipt {
            f.boxd.state().claim_reply = None;
            f.boxd.fail_next(
                "DestroyVm",
                crate::cloud_hubs::BoxdError::PermissionDenied { op: "DestroyVm" },
            );
        }
        let mut diagnostic = Diagnostic::default();
        let result = launch(
            &f.hubs,
            tenant(),
            &f.account,
            f.slot,
            &f.image,
            &mut diagnostic,
        )
        .await;
        assert!(matches!(result, Err(Error::Fleet)));
        let store = &f.hubs.makings;
        let (name, generation) = store.account_vm(tenant()).await.unwrap().unwrap();
        assert_eq!(name, f.account.name);
        assert_eq!(
            f.boxd.state().machines[&name].labels[GENERATION],
            generation
        );
        assert!(!store.reserve_vm(tenant(), "other", "next").await.unwrap());
        assert_eq!(
            diagnostic.cleanup,
            if lose_receipt {
                "create_uncertain"
            } else {
                "destroy_uncertain"
            }
        );
    }
}

#[tokio::test]
async fn confirmed_rollback_frees_capacity_but_late_release_cannot_delete_replacement() {
    let f = Fixture::new();
    let store = &f.hubs.makings;
    f.boxd.state().claim_reply = None;
    let mut diagnostic = Diagnostic::default();
    let result = launch(
        &f.hubs,
        tenant(),
        &f.account,
        f.slot,
        &f.image,
        &mut diagnostic,
    )
    .await;
    assert!(matches!(result, Err(Error::Fleet)));
    assert_eq!(diagnostic.cleanup, "destroy_confirmed");
    assert!(store.account_vm(tenant()).await.unwrap().is_none());
    assert!(!f.boxd.state().machines.contains_key(&f.account.name));
    assert!(store
        .reserve_vm(tenant(), &f.account.name, "next")
        .await
        .unwrap());
    store.release_vm(tenant(), "stale").await.unwrap();
    assert_eq!(
        store.account_vm(tenant()).await.unwrap(),
        Some((f.account.name, "next".into()))
    );
}

#[tokio::test]
async fn release_failure_preserves_launch_error_and_reservation() {
    let mut f = Fixture::new();
    let store = Arc::new(MemoryMakings::default());
    store.fail_next_release();
    f.hubs.makings = store;
    f.boxd.state().claim_reply = None;
    let mut diagnostic = Diagnostic::default();
    let result = launch(
        &f.hubs,
        tenant(),
        &f.account,
        f.slot,
        &f.image,
        &mut diagnostic,
    )
    .await;
    assert_eq!(diagnostic.stage, "claim");
    assert_eq!(diagnostic.cleanup, "release_uncertain");
    assert!(f.boxd.state().machines.is_empty());
    let (name, generation) = f.hubs.makings.account_vm(tenant()).await.unwrap().unwrap();
    assert_eq!(name, f.account.name);
    assert!(!generation.is_empty());
    assert!(matches!(result, Err(Error::Fleet)));
    let calls = f.boxd.calls();
    assert_eq!(calls.last().unwrap(), "DestroyVm fake:1");
    for op in ["BuildMachine ", "DestroyVm "] {
        assert_eq!(calls.iter().filter(|call| call.starts_with(op)).count(), 1);
    }
    assert!(!f
        .hubs
        .makings
        .reserve_vm(tenant(), "other", "next")
        .await
        .unwrap());
}

impl Fixture {
    async fn launch(&self, diagnostic: &mut Diagnostic) -> Result<Value, Error> {
        launch(
            &self.hubs,
            tenant(),
            &self.account,
            self.slot.clone(),
            &self.image,
            diagnostic,
        )
        .await
    }

    async fn publish(&self) -> String {
        let receipt = self.launch(&mut Diagnostic::default()).await.unwrap();
        receipt["machines"][0]["labels"][GENERATION]
            .as_str()
            .unwrap()
            .into()
    }

    async fn cancel(&self, generation: &str) -> Result<Value, Error> {
        let account = Account::new("tenant".into(), "subject")
            .reserved(&self.hubs, tenant())
            .await?;
        let action = serde_json::from_value(
            json!({"action":"cancel","name":self.slot.name,"generation":generation}),
        )
        .unwrap();
        lifecycle(
            &self.hubs,
            tenant(),
            &account,
            action,
            &mut Diagnostic::default(),
        )
        .await
    }
}

#[tokio::test]
async fn delayed_cancel_never_destroys_a_replacement_or_releases_its_capacity() {
    let f = Fixture::new();
    let first = f.publish().await;
    f.cancel(&first).await.unwrap();
    assert_eq!(f.boxd.calls().last().unwrap(), "DestroyVm fake:1");
    assert!(f.hubs.makings.account_vm(tenant()).await.unwrap().is_none());
    let next = f.publish().await;
    let calls = f.boxd.calls();
    assert!(
        serde_json::from_value::<Request>(json!({"action":"cancel","name":f.slot.name})).is_err()
    );
    for stale in [&first[..], "", "bad"] {
        assert!(matches!(f.cancel(stale).await, Err(Error::Fleet)));
    }
    assert_eq!(calls, f.boxd.calls());
    assert_eq!(
        f.boxd.state().machines[&f.slot.name].labels[GENERATION],
        next
    );
    assert_eq!(
        f.hubs.makings.account_vm(tenant()).await.unwrap(),
        Some((f.slot.name.clone(), next.clone()))
    );
    f.cancel(&next).await.unwrap();
    assert!(f.boxd.state().machines.is_empty());
}

#[tokio::test]
async fn cancellation_requires_provider_attestation_and_confirmed_destroy() {
    let f = Fixture::new();
    let original = f.publish().await;
    let set_generation = |value: String| {
        f.boxd
            .state()
            .machines
            .get_mut(&f.slot.name)
            .unwrap()
            .labels
            .insert(GENERATION.into(), value);
    };
    set_generation("replacement".into());
    assert!(f.cancel(&original).await.is_err());
    assert!(!f
        .boxd
        .calls()
        .iter()
        .any(|call| call.starts_with("DestroyVm")));
    set_generation(original.clone());
    f.boxd.fail_next(
        "DestroyVm",
        crate::cloud_hubs::BoxdError::PermissionDenied { op: "DestroyVm" },
    );
    assert!(f.cancel(&original).await.is_err());
    assert_eq!(
        f.hubs.makings.account_vm(tenant()).await.unwrap(),
        Some((f.slot.name.clone(), original))
    );
}
mod automatic;
mod recovery_tests;
mod refusals;
