use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use super::FakeProvider;
use crate::provider::{MachineOrigin, NewMachine, VmProvider};

const PRIVATE: &str = "aura-hub-1";
const SHARED: &str = "aura-re36-aa";

/// A fake with one private and one shared machine, made with a member
/// key, then answering as an `org`-kind key.
async fn org_key_fake() -> FakeProvider {
    let fake = FakeProvider::new();
    let private = NewMachine::named(PRIVATE);
    let shared = NewMachine {
        shared: true,
        ..NewMachine::named(SHARED)
    };
    for spec in [private, shared] {
        fake.create(&spec, &MachineOrigin::Fresh)
            .await
            .expect("create");
    }
    fake.reach_only_shared(true);
    fake
}

#[tokio::test]
async fn cancellation_requires_the_named_machines_current_generation() {
    let fake = FakeProvider::new();
    let generation = "a".repeat(64);
    let machine = fake
        .create(&NewMachine::named(PRIVATE), &MachineOrigin::Fresh)
        .await
        .expect("create");
    // A live but unmanaged machine does not have a generation to cancel.
    assert!(fake.cancel_generation(PRIVATE, &generation).await.is_err());
    fake.set_labels(
        PRIVATE,
        &BTreeMap::from([("aura.generation".into(), generation.clone())]),
    )
    .await
    .expect("label");
    assert!(fake
        .cancel_generation(&machine.id, &generation)
        .await
        .is_err());
    assert!(fake
        .cancel_generation(PRIVATE, &"b".repeat(64))
        .await
        .is_err());
    fake.refuse("CancelGeneration");
    assert!(fake.cancel_generation(PRIVATE, &generation).await.is_err());
    assert_eq!(fake.machine(PRIVATE).expect("still live").id, machine.id);
    fake.allow("CancelGeneration");
    fake.cancel_generation(PRIVATE, &generation)
        .await
        .expect("cancel");
    assert!(fake.machine(PRIVATE).is_none());
    // Absence after a previous success isn't a new acknowledgment.
    assert!(fake.cancel_generation(PRIVATE, &generation).await.is_err());
    assert!(fake.calls_matching("Destroy(").is_empty());
}

#[tokio::test]
async fn machines_keep_whether_they_are_shared() {
    let fake = org_key_fake().await;
    assert_eq!(fake.machine(PRIVATE).map(|m| m.shared), Some(false));
    assert_eq!(fake.machine(SHARED).map(|m| m.shared), Some(true));
}

#[tokio::test]
async fn an_org_key_neither_gets_nor_lists_a_private_machine() {
    let fake = org_key_fake().await;
    assert!(fake.get(PRIVATE).await.expect("get").is_none());
    let id = fake.machine(PRIVATE).expect("private").id;
    assert!(fake.get(&id).await.expect("get by id").is_none());
    assert!(fake.get(SHARED).await.expect("get").is_some());
    let listed: Vec<String> = fake
        .list(&[])
        .await
        .expect("list")
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(listed, vec![SHARED.to_string()]);
}

#[tokio::test]
async fn an_org_key_acts_on_a_private_machine_as_on_an_unknown_one() {
    let fake = org_key_fake().await;
    let timeout = Duration::from_secs(1);
    let unknown = fake
        .exec("aura-nowhere", "true", None, timeout)
        .await
        .expect_err("unknown");
    let private = fake
        .exec(PRIVATE, "true", None, timeout)
        .await
        .expect_err("private");
    assert_eq!(
        private.to_string(),
        unknown.to_string().replace("aura-nowhere", PRIVATE)
    );
    assert!(private.is_not_found());
    let labels = BTreeMap::from([("aura.role".to_string(), "agent".to_string())]);
    assert!(fake.set_labels(PRIVATE, &labels).await.is_err());
    assert!(fake.wake(PRIVATE).await.is_err());
    assert!(fake.hibernate(PRIVATE).await.is_err());
    assert!(fake.upload(PRIVATE, "/tmp/x", b"x".to_vec()).await.is_err());
    assert!(fake.download(PRIVATE, "/tmp/x", 10).await.is_err());
    assert!(fake.rename(PRIVATE, "aura-other").await.is_err());
    fake.destroy(PRIVATE).await.expect("gone is not an error");
    assert!(
        fake.machine(PRIVATE).is_some(),
        "out of reach, not destroyed"
    );
    assert!(fake.exec(SHARED, "true", None, timeout).await.is_ok());
    let calls = fake.calls();
    assert!(
        calls.contains(&format!("Exec({PRIVATE}, true)")),
        "{calls:?}"
    );
    assert!(calls.contains(&format!("Destroy({PRIVATE})")), "{calls:?}");
}

#[tokio::test]
async fn an_org_key_makes_shared_machines_and_a_member_key_reaches_all() {
    let fake = org_key_fake().await;
    let made = fake
        .create(&NewMachine::named("aura-re36-bb"), &MachineOrigin::Fresh)
        .await
        .expect("create");
    assert!(made.shared);
    fake.reach_only_shared(false);
    assert!(fake.get(PRIVATE).await.expect("get").is_some());
    assert_eq!(fake.list(&[]).await.expect("list").len(), 3);
    fake.on_exec(Arc::new(|_, _, _| crate::ExecOutput::default()));
    assert!(fake
        .exec(PRIVATE, "true", None, Duration::from_secs(1))
        .await
        .is_ok());
}
