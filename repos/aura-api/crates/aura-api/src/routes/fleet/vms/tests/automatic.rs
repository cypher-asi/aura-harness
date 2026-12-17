use super::*;

fn owner() -> Account {
    Account::new("tenant".into(), "subject")
}

async fn sleeping() -> (Fixture, Arc<MemoryMakings>, Vm) {
    let mut f = Fixture::new();
    let store = Arc::new(MemoryMakings::default());
    f.hubs.makings = store.clone();
    f.publish().await;
    let vm = {
        let mut state = f.boxd.state();
        let vm = state.machines.get_mut(&f.slot.name).unwrap();
        vm.status = VmStatus::Stopped;
        vm.clone()
    };
    (f, store, vm)
}

#[tokio::test]
async fn separate_slot_preserves_sleeping_assignment() {
    let (f, store, first) = sleeping().await;
    let before = f.boxd.calls().len();
    let mut d = Diagnostic::default();
    let member = "e".repeat(64);
    assert!(owner()
        .choose(&f.hubs, tenant(), &member, &mut d)
        .await
        .is_err());
    assert_eq!(d.stage, "capacity");
    store.grant_slots(tenant(), vec![2]);
    assert!(owner()
        .choose(&f.hubs, tenant(), &"d".repeat(64), &mut d)
        .await
        .is_err());
    assert_eq!(d.stage, "reservation_occupied");
    let mut second = owner();
    second
        .choose(&f.hubs, tenant(), &member, &mut d)
        .await
        .unwrap();
    assert_eq!(second.name, format!("{}-2", first.name));
    let slot = second.slot(&member, "other", &f.image).unwrap();
    f.boxd.state().claim_reply = Some(
        json!({"node_id":second.name,"build":f.image.build,"port":8080,"protocol":2,"sealed":0})
            .to_string(),
    );
    let receipt = launch(&f.hubs, tenant(), &second, slot, &f.image, &mut d)
        .await
        .unwrap();
    assert_eq!(receipt["machines"][0]["name"], second.name);
    assert_eq!(f.boxd.state().machines[&first.name], first);
    for call in &f.boxd.calls()[before..] {
        assert!(
            !call
                .split_whitespace()
                .any(|word| word == first.name || word == "fake:1"),
            "{call}"
        );
    }
    check_install(&f, &second.name).await;
}

async fn check_install(f: &Fixture, name: &str) {
    let target = owner().target(&f.hubs, tenant(), name).await.unwrap();
    assert!(current(&f.hubs, &target).await.unwrap().is_some());
    f.boxd
        .state()
        .machines
        .get_mut(name)
        .unwrap()
        .labels
        .insert("aura.install".into(), "foreign".into());
    assert!(current(&f.hubs, &target).await.is_err());
}

#[tokio::test]
async fn unbound_primary_cannot_be_adopted_or_bypassed() {
    let mut f = Fixture::new();
    let store = Arc::new(MemoryMakings::default());
    store.grant_slots(tenant(), vec![1]);
    f.hubs.makings = store;
    f.hubs
        .makings
        .reserve_vm(tenant(), &f.slot.name, &"a".repeat(64))
        .await
        .unwrap();
    let mut diagnostic = Diagnostic::default();
    assert!(owner()
        .choose(&f.hubs, tenant(), &"e".repeat(64), &mut diagnostic)
        .await
        .is_err());
    assert_eq!(diagnostic.stage, "reservation_occupied");
    assert_eq!(f.boxd.calls(), [format!("GetVm {}", f.slot.name)]);
}

async fn legacy(grants: Vec<i16>) -> Fixture {
    let mut f = Fixture::new();
    let store = Arc::new(MemoryMakings::default());
    store.grant_slots(tenant(), grants);
    f.hubs.makings = store;
    let generation = "a".repeat(64);
    assert!(f
        .hubs
        .makings
        .reserve_vm(tenant(), &f.slot.name, &generation)
        .await
        .unwrap());
    f.slot.labels.insert(GENERATION.into(), generation);
    f.restore().await.unwrap();
    f
}

#[tokio::test]
async fn unenrolled_primary_allows_a_different_member() {
    let f = legacy(vec![2, 3]).await;
    let before = f.boxd.calls().len();
    let first = f.boxd.state().machines[&f.slot.name].clone();
    let member = "e".repeat(64);
    let mut second = owner();
    second
        .choose(&f.hubs, tenant(), &member, &mut Diagnostic::default())
        .await
        .unwrap();
    assert_eq!(second.name, format!("{}-2", f.slot.name));
    f.boxd.state().claim_reply = Some(
        json!({"node_id":second.name,"build":f.image.build,"port":8080,"protocol":2,"sealed":0})
            .to_string(),
    );
    let attempt = || async {
        let slot = second.slot(&member, "new", &f.image).unwrap();
        launch(
            &f.hubs,
            tenant(),
            &second,
            slot,
            &f.image,
            &mut Diagnostic::default(),
        )
        .await
    };
    let (a, b) = tokio::join!(attempt(), attempt());
    assert_ne!(a.is_ok(), b.is_ok());
    refused(&f, &member, "reservation_occupied").await;
    assert_eq!(f.boxd.state().machines[&first.name], first);
    for call in &f.boxd.calls()[before..] {
        assert!(!call.contains("fake:1"));
        if call.split_whitespace().any(|word| word == first.name) {
            assert_eq!(call, &format!("GetVm {}", first.name));
        }
    }
    let rows = f.hubs.makings.vm_slots(tenant()).await.unwrap();
    assert_eq!(rows.len(), 2);
    let primary = rows.iter().find(|r| r.ordinal == 0).unwrap();
    assert_eq!(primary.machine, first.name);
    assert_eq!(primary.generation, first.labels[GENERATION]);
    assert!(primary.binding.is_none());
    assert!(f
        .hubs
        .makings
        .read_recovery(tenant(), &primary.machine, &primary.generation)
        .await
        .unwrap()
        .is_none());
}

async fn refused(f: &Fixture, member: &str, stage: &str) {
    let mut d = Diagnostic::default();
    let before = f.boxd.calls().len();
    assert!(owner()
        .choose(&f.hubs, tenant(), member, &mut d)
        .await
        .is_err());
    assert_eq!(d.stage, stage);
    assert!(f.boxd.calls()[before..]
        .iter()
        .all(|c| c.starts_with("GetVm ")));
}

#[tokio::test]
async fn unenrolled_primary_is_not_capacity_or_recovery_authority() {
    use crate::cloud_hubs::boxd::BoxdError;
    let member = "e".repeat(64);
    refused(&legacy(vec![]).await, &member, "capacity").await;
    let f = legacy(vec![2]).await;
    refused(&f, &"d".repeat(64), "reservation_occupied").await;
    f.boxd
        .fail_next("GetVm", BoxdError::PermissionDenied { op: "GetVm" });
    refused(&f, &member, "reservation_occupied").await;
    assert!(f
        .hubs
        .makings
        .attach_recovery(tenant(), &f.slot.name, &f.slot.labels[GENERATION], "broken")
        .await
        .unwrap());
    refused(&f, &member, "reservation_occupied").await;
}

#[tokio::test]
async fn ambiguous_legacy_identity_blocks_spare_grants() {
    for key in [
        "aura.agent",
        "aura.install",
        "aura.owner",
        GENERATION,
        LABEL_USER,
        recovery::HASH,
    ] {
        let f = legacy(vec![2]).await;
        f.boxd
            .state()
            .machines
            .get_mut(&f.slot.name)
            .unwrap()
            .labels
            .insert(key.into(), "!".into());
        refused(&f, &"e".repeat(64), "reservation_occupied").await;
    }
}
