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
            coordinator_slots: false,
            boxd: Arc::new(boxd.clone()),
            makings: Arc::new(MemoryMakings::default()),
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
            &self.account.owner,
            tenant(),
            &mut "test",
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
            &mut "test",
        )
        .await
    }
}

#[tokio::test]
async fn restore_rechecks_exact_capture_then_verifies_and_claims_by_id() {
    let f = Fixture::new();
    let result = f.restore().await.unwrap();
    let calls = f.boxd.calls();
    assert_eq!(calls.len(), 7);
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
    assert!(result["claimed"].get("unexpected").is_none());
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
        &f.account.owner,
        tenant(),
        &mut "test"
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
