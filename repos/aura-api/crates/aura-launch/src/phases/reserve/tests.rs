use crate::fake::Call;
use crate::fake::Row;
use crate::phases::tests::{refused, Fixture, BASE};
use crate::wire::{Code, LaunchState, Next, Phase};

#[tokio::test]
async fn slow_legacy_checks_overlap_within_a_bound() {
    use crate::fake::FakeFault;
    use crate::store::LaunchStore;

    let f = Fixture::new();
    for ordinal in 0..12 {
        let machine = crate::record::numbered(BASE, ordinal);
        f.store
            .add_legacy(ordinal, &machine, &format!("{ordinal:064x}"), None);
    }
    let slots = f.store.slots().await.unwrap();
    f.provider.fail(Call::Get, FakeFault::Stall, 12);
    tokio::select! {
        _ = super::check_legacy(f.env(), &slots, "member") => panic!("checks should still be pending"),
        () = f.provider.stalled() => {}
    }
    assert_eq!(f.provider.calls_of(Call::Get).len(), 8);
    assert!(f.store.contents().launches.is_empty());
}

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

/// The user's decision: no fixed number of slots. A second member of the
/// same user gets a new machine, with no grant, instead of a refusal.
#[tokio::test]
async fn a_second_member_gets_a_new_machine_without_any_grant() {
    let f = Fixture::new();
    let (first, _) = f.launched().await;
    let second = f.start_with(&f.request("key-b", 'b')).await.unwrap();
    assert_eq!(f.run(second.id).await.state, LaunchState::ReadyServer);
    assert_eq!(f.launch(first).machine, BASE);
    assert_eq!(f.launch(second.id).machine, format!("{BASE}-1"));
    assert_eq!(
        f.provider.calls_of(Call::Create),
        vec![BASE.to_owned(), format!("{BASE}-1")]
    );
    assert_eq!(f.leftovers(), (2, 2));
}

/// Ordinals do not stop at 63, the old fixed ceiling.
#[tokio::test]
async fn launches_continue_past_ordinal_63() {
    let f = Fixture::new();
    for ordinal in 0..=63_u16 {
        let member = format!("{ordinal:064x}");
        let generation = format!("{:064x}", u32::from(ordinal) + 1000);
        let machine = crate::record::numbered(BASE, ordinal);
        f.store
            .add_legacy(ordinal, &machine, &generation, Some(&member));
    }
    let started = f.start().await.unwrap();
    assert_eq!(f.launch(started.id).machine, format!("{BASE}-64"));
}

/// A name a destroyed machine left is used again before a new one.
#[tokio::test]
async fn a_freed_name_is_taken_before_a_new_one() {
    let f = Fixture::new();
    let (first, _) = f.launched().await;
    let second = f.start_with(&f.request("key-b", 'b')).await.unwrap();
    f.cancel(first).await.unwrap();
    assert_eq!(f.store.contents().rows.len(), 1, "only b's reservation");
    let third = f.start_with(&f.request("key-c", 'c')).await.unwrap();
    assert_eq!(f.launch(second.id).machine, format!("{BASE}-1"));
    assert_eq!(f.launch(third.id).machine, BASE);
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
/// and is never adopted; the next name is taken instead, with no grant.
#[tokio::test]
async fn a_provider_machine_without_a_row_occupies_its_slot_and_is_left_alone() {
    let f = Fixture::new();
    f.provider.add_foreign(BASE, &"f".repeat(64));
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

/// Names boxd holds with no reservation are passed, each read once, up to
/// `MAX_UNRESERVED` per start; past that the start asks for support
/// instead of reading boxd for the whole request. Nothing is made.
#[tokio::test]
async fn unreserved_machines_are_passed_up_to_a_bound() {
    use super::MAX_UNRESERVED;
    let orphans = |f: &Fixture, n: usize| {
        for ordinal in 0..n {
            let name = crate::record::numbered(BASE, u16::try_from(ordinal).unwrap());
            f.provider.add_foreign(&name, &format!("{ordinal:064x}"));
        }
    };
    let f = Fixture::new();
    orphans(&f, MAX_UNRESERVED - 1);
    let started = f.start().await.unwrap();
    let expected = format!("{BASE}-{}", MAX_UNRESERVED - 1);
    assert_eq!(f.launch(started.id).machine, expected);
    let f = Fixture::new();
    orphans(&f, MAX_UNRESERVED);
    let failure = refused(f.start().await);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::CapacityExhausted, Next::ContactSupport)
    );
    assert!(
        failure.message.contains("never taken over"),
        "{}",
        failure.message
    );
    assert!(f.provider.calls_of(Call::Create).is_empty());
    assert!(f.store.contents().rows.is_empty());
}

/// Another member's machine on slot 0 no longer refuses: the launch takes
/// the next name and leaves it alone.
#[tokio::test]
async fn another_members_machine_on_slot_0_is_passed_not_refused() {
    let f = Fixture::new();
    f.store
        .add_legacy(0, BASE, &"e".repeat(64), Some(&"b".repeat(64)));
    f.provider.add_foreign(BASE, &"e".repeat(64));
    let started = f.start().await.unwrap();
    assert_eq!(f.launch(started.id).machine, format!("{BASE}-1"));
    for (call, what) in &f.provider.state().calls {
        if call.mutates() {
            assert_ne!(what, BASE, "{call:?} touched the other member's machine");
        }
    }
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

/// RUS1001's case, on the reserve phase, and the production refusal this
/// change removes: a different member launches beside a sleeping legacy
/// primary, with no grant, and the primary is never adopted, woken,
/// claimed or enrolled.
#[tokio::test]
async fn a_different_member_launches_beside_a_sleeping_legacy_primary() {
    let f = Fixture::new();
    let instance = legacy(&f, Some(&"b".repeat(64)));
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert_eq!(f.launch(id).machine, format!("{BASE}-1"));
    f.cancel(id).await.unwrap();
    untouched(&f, &instance);
    assert_eq!(f.store.contents().rows.len(), 1, "the legacy row stays");
}

#[tokio::test]
async fn the_legacy_primarys_own_member_is_told_to_wake_it() {
    let f = Fixture::new();
    let instance = legacy(&f, Some(&"a".repeat(64)));
    let failure = refused(f.start().await);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::MemberAlreadyPlaced, Next::None)
    );
    assert!(failure.message.contains("sleeping"), "{}", failure.message);
    untouched(&f, &instance);
}

/// A legacy primary whose owner cannot be read blocks placement, since
/// its member might be the one asking.
#[tokio::test]
async fn a_legacy_primary_of_unknown_owner_blocks_placement() {
    let f = Fixture::new();
    let instance = legacy(&f, None);
    let failure = refused(f.start().await);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::CapacityExhausted, Next::ContactSupport)
    );
    assert!(
        failure.message.contains("no member recorded"),
        "{}",
        failure.message
    );
    untouched(&f, &instance);
    let f = Fixture::new();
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

#[tokio::test]
async fn start_never_adopts_another_intent_or_discloses_its_launch() {
    use crate::wire::{NodeToken, PlanChoice};
    let f = Fixture::new();
    let (id, _) = f.launched().await;
    let before = f.launch(id);
    let mut install = f.request("key-1", 'a');
    install.install = "other".into();
    let mut plan = f.request("key-1", 'a');
    plan.plan = Some(PlanChoice::Claude);
    for request in [install, plan, f.request("key-1", 'b')] {
        let failure = refused(f.start_with(&request).await);
        assert_eq!(failure.code, Code::RequestInvalid);
        assert_eq!(failure.launch, None);
    }
    for key in ["key-1", "fresh"] {
        let mut request = f.request(key, 'a');
        request.node_token_hash = NodeToken::from_bytes([0; 32]).hash();
        let failure = refused(f.start_with(&request).await);
        let expected = if key == "key-1" {
            Code::NodeTokenMismatch
        } else {
            Code::MemberAlreadyPlaced
        };
        assert_eq!(failure.code, expected);
        assert_eq!(failure.launch, None);
    }
    assert_eq!(f.launch(id), before);
    assert_eq!(f.leftovers(), (1, 1));
}
