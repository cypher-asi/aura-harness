use crate::fake::Call;
use crate::fake::Row;
use crate::phases::tests::{refused, Fixture, BASE};
use crate::wire::{Code, LaunchState, Next, Phase};

#[tokio::test]
async fn the_first_launch_takes_slot_0_and_a_repeat_finds_it() {
    let f = Fixture::new();
    let first = f.start().await.unwrap();
    let launch = f.launch(first.id);
    assert_eq!((launch.ordinal, launch.machine.as_str()), (0, BASE));
    assert_eq!(f.store.contents().rows[0].generation, launch.generation);
    // The same key, and another key for the same member, find it.
    assert_eq!(f.start().await.unwrap().id, first.id);
    let again = f.request("key-2", 'a');
    assert_eq!(f.start_with(&again).await.unwrap().id, first.id);
    assert_eq!(f.store.contents().launches.len(), 1);
    assert_eq!(f.store.contents().rows.len(), 1);
}

#[tokio::test]
async fn a_member_with_a_machine_is_told_to_wake_it() {
    let f = Fixture::new();
    let member = "a".repeat(64);
    f.store.add_legacy(0, BASE, &"e".repeat(64), Some(&member));
    f.provider.add_foreign(BASE, &"e".repeat(64));
    let failure = refused(f.start().await);
    assert_eq!(
        (failure.phase, &failure.code, failure.next),
        (Phase::Reserve, &Code::MemberAlreadyPlaced, Next::None)
    );
    assert!(
        failure.message.contains(BASE) && failure.message.contains("running"),
        "{}",
        failure.message
    );
    assert_eq!(f.provider.calls_of(Call::Create), Vec::<String>::new());
}

/// RUS1001's case: a machine at boxd with no reservation occupies slot 0
/// and is never adopted; a granted slot 1 is taken instead.
#[tokio::test]
async fn a_provider_machine_without_a_row_occupies_its_slot_and_is_left_alone() {
    let f = Fixture::new();
    f.provider.add_foreign(BASE, &"f".repeat(64));
    f.store.grant(1);
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert_eq!(f.launch(id).machine, format!("{BASE}-1"));
    let foreign = f.provider.state().vms[BASE].clone();
    assert!(foreign.instance.starts_with("foreign:"));
    for (call, what) in &f.provider.state().calls {
        if call.mutates() {
            assert_ne!(what, &foreign.instance, "{call:?} touched the namesake");
            assert_ne!(what, BASE, "{call:?} touched the namesake");
        }
    }
}

#[tokio::test]
async fn with_no_free_slot_every_occupant_is_listed() {
    let f = Fixture::new();
    f.store
        .add_legacy(0, BASE, &"e".repeat(64), Some(&"b".repeat(64)));
    f.provider.add_foreign(BASE, &"e".repeat(64));
    let failure = refused(f.start().await);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::CapacityExhausted, Next::AskAdmin)
    );
    assert!(failure.message.contains("Slot 0"), "{}", failure.message);
    assert!(
        failure
            .message
            .contains("holds member bbbbbbbbbbbb, running"),
        "{}",
        failure.message
    );
    assert!(
        failure.message.contains("no other slot grants"),
        "{}",
        failure.message
    );
    // A machine with no reservation asks for support instead.
    let f = Fixture::new();
    f.provider.add_foreign(BASE, &"f".repeat(64));
    let failure = refused(f.start().await);
    assert_eq!(failure.next, Next::ContactSupport);
    assert!(
        failure.message.contains("no reservation"),
        "{}",
        failure.message
    );
}

#[tokio::test]
async fn a_lost_race_for_the_slot_is_contended_and_writes_nothing() {
    let f = Fixture::new();
    f.store.contents().racing = Some(Row {
        ordinal: 0,
        machine: BASE.into(),
        generation: "d".repeat(64),
        member: Some("b".repeat(64)),
    });
    let failure = refused(f.start().await);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::SlotContended, Next::Retry)
    );
    assert!(f.store.contents().launches.is_empty());
    assert_eq!(f.store.contents().rows.len(), 1, "only the winner's row");
}

/// A legacy machine made before members were recorded, sleeping, for
/// `agent`, on slot 0 (EXP294's case).
fn legacy(f: &Fixture, agent: Option<&str>) -> String {
    let generation = "e".repeat(64);
    f.store.add_legacy(0, BASE, &generation, None);
    f.provider.add_foreign(BASE, &generation);
    let mut state = f.provider.state();
    let vm = state.vms.get_mut(BASE).unwrap();
    vm.status = crate::provider::VmStatus::Stopped;
    if let Some(agent) = agent {
        vm.labels.insert("aura.agent".into(), agent.into());
    }
    vm.instance.clone()
}

/// Nothing changed the legacy machine: every mutating call named another.
fn untouched(f: &Fixture, instance: &str) {
    let state = f.provider.state();
    assert_eq!(state.vms[BASE].status, crate::provider::VmStatus::Stopped);
    for (call, what) in &state.calls {
        if call.mutates() {
            assert!(
                what != instance && what != BASE,
                "{call:?} touched the legacy machine"
            );
        }
    }
    assert!(!state.enrolled.contains(instance));
}

/// RUS1001's case, on the reserve phase: a different member takes a
/// granted slot beside a sleeping legacy primary, which is never adopted,
/// woken, claimed or enrolled.
#[tokio::test]
async fn a_different_member_launches_beside_a_sleeping_legacy_primary() {
    let f = Fixture::new();
    let instance = legacy(&f, Some(&"b".repeat(64)));
    let failure = refused(f.start().await);
    assert_eq!(failure.code, Code::CapacityExhausted, "no grant yet");
    assert!(
        failure.message.contains("no member recorded, sleeping"),
        "{}",
        failure.message
    );
    f.store.grant(2);
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert_eq!(f.launch(id).machine, format!("{BASE}-2"));
    f.cancel(id).await.unwrap();
    untouched(&f, &instance);
    assert_eq!(f.store.contents().rows.len(), 1, "the legacy row stays");
}

#[tokio::test]
async fn the_legacy_primarys_own_member_is_told_to_wake_it() {
    let f = Fixture::new();
    f.store.grant(1);
    let instance = legacy(&f, Some(&"a".repeat(64)));
    let failure = refused(f.start().await);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::MemberAlreadyPlaced, Next::None)
    );
    assert!(failure.message.contains("sleeping"), "{}", failure.message);
    untouched(&f, &instance);
}

/// A legacy primary whose owner cannot be read blocks the spare grants,
/// since its member might be the one asking.
#[tokio::test]
async fn a_legacy_primary_of_unknown_owner_blocks_spare_slots() {
    let f = Fixture::new();
    f.store.grant(1);
    let instance = legacy(&f, None);
    let failure = refused(f.start().await);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::CapacityExhausted, Next::ContactSupport)
    );
    untouched(&f, &instance);
    let f = Fixture::new();
    f.store.grant(1);
    legacy(&f, Some(&"b".repeat(64)));
    f.provider.fail(
        Call::Get,
        crate::fake::FakeFault::Error(crate::wire::messages::ProviderStatus::PermissionDenied),
        2,
    );
    let failure = refused(f.start().await);
    assert!(
        matches!(
            failure.code,
            Code::CapacityExhausted | Code::ServiceNotReady
        ),
        "{failure:?}"
    );
    assert!(f.provider.calls_of(Call::Create).is_empty());
}
