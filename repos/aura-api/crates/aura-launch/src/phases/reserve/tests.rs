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
