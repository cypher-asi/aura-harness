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
    assert!(f.boxd.calls().is_empty());
}
