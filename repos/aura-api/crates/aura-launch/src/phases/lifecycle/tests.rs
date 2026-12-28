mod preflight;

use crate::fake::{Call, FakeFault};
use crate::phases::tests::{Fixture, BASE};
use crate::phases::{reclaim, sleep, wake, Failed};
use crate::provider::VmStatus;
use crate::wire::messages::ProviderStatus;
use crate::wire::{ClaimRequest, Code, LaunchState, LifecycleRequest, NodeToken, Phase};
use uuid::Uuid;

const REQUEST: LifecycleRequest = LifecycleRequest { protocol: 1 };

/// A launch that reached `ready`.
async fn ready(f: &Fixture) -> Uuid {
    let (id, _) = f.launched().await;
    assert_eq!(f.ready(id).await.unwrap().state, LaunchState::Ready);
    id
}

fn status(f: &Fixture) -> VmStatus {
    f.provider.state().vms[BASE].status
}

#[tokio::test]
async fn a_ready_machine_sleeps_and_wakes_to_ready() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let slept = sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    assert_eq!(
        (slept.phase, slept.state),
        (Phase::Sleep, LaunchState::Sleeping)
    );
    assert_eq!(status(&f), VmStatus::Stopped);
    f.provider.state().boot_polls = 2;
    let woken = wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .unwrap();
    assert_eq!(
        (woken.phase, woken.state, woken.retry_after),
        (Phase::Wake, LaunchState::Pending, Some(2))
    );
    let view = f.run(id).await;
    assert_eq!((view.phase, view.state), (Phase::Wake, LaunchState::Ready));
    assert_eq!(status(&f), VmStatus::Running);
    assert_eq!(
        f.provider.calls_of(Call::Create).len(),
        1,
        "never made again"
    );
}

#[tokio::test]
async fn a_failed_wake_keeps_the_machine_asleep() {
    let f = Fixture::new();
    let id = ready(&f).await;
    sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    f.provider
        .fail(Call::Start, FakeFault::Error(ProviderStatus::Internal), 1);
    let Err(Failed::Launch(failure)) = wake(f.env(), &f.caller, id, &REQUEST, &f.owner()).await
    else {
        panic!("expected a refusal")
    };
    assert_eq!(
        (failure.phase, &failure.code),
        (Phase::Wake, &Code::ProviderRefused)
    );
    assert_eq!(f.launch(id).state, LaunchState::Sleeping);
    // A wake whose node never answers times out, and is still kept.
    f.provider.state().boot_polls = u32::MAX;
    wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .unwrap();
    f.clock
        .advance_secs(crate::phases::lifecycle::WAKE_DEADLINE_SECS + 1);
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Sleeping);
    assert_eq!(view.failure.unwrap().code, Code::NodeUnreachable);
    assert!(
        f.provider.calls_of(Call::Destroy).is_empty(),
        "never destroyed"
    );
    assert_eq!(f.leftovers(), (1, 1));
}

#[tokio::test]
async fn a_machine_that_is_not_the_launchs_is_left_alone() {
    let f = Fixture::new();
    let id = ready(&f).await;
    f.provider.state().vms.remove(BASE);
    f.provider.add_foreign(BASE, &"f".repeat(64));
    let Err(Failed::Launch(failure)) = sleep(f.env(), id, &REQUEST, &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(failure.code, Code::SlotConflict);
    assert!(f.provider.calls_of(Call::Hibernate).is_empty());
}

/// The old path destroyed the machine and released its reservation: the
/// member's next start closes the stale launch and makes a new one.
#[tokio::test]
async fn a_launch_whose_reservation_is_gone_is_closed_by_the_next_start() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let generation = f.launch(id).generation;
    f.provider.state().vms.clear();
    f.store
        .contents()
        .rows
        .retain(|row| row.generation != generation);
    let again = f.start_with(&f.request("key-2", 'a')).await.unwrap();
    assert_ne!(again.id, id);
    assert_eq!(f.launch(id).state, LaunchState::Failed);
    assert_eq!(f.run(again.id).await.state, LaunchState::ReadyServer);
}

/// A claim for the fixture's agent with a token the launch never saw.
fn claim_again(byte: u8) -> ClaimRequest {
    ClaimRequest {
        protocol: 1,
        agent: "a".repeat(64),
        expected_generation: None,
        node_token: NodeToken::from_bytes([byte; 32]),
    }
}

/// A hub that restarted has lost the launch's token: its owner claims the
/// node again with a new one, found by member, and nothing else changes.
#[tokio::test]
async fn a_ready_machines_node_takes_a_new_token_from_its_owner() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let before = f.launch(id);
    let request = claim_again(9);
    let view = reclaim(f.env(), &request, &f.owner()).await.unwrap();
    assert_eq!((view.id, view.state), (id, LaunchState::Ready));
    assert_eq!(view.machine.unwrap().node, before.body.claimed);
    let claims = f.node.script().claims.clone();
    let hashes: Vec<&str> = claims.iter().map(|(_, hash)| hash.as_str()).collect();
    let (old, new) = (f.token.hash().to_hex(), request.node_token.hash().to_hex());
    assert_eq!(hashes, [old.as_str(), new.as_str()], "claimed once more");
    assert!(claims.iter().all(|(node, _)| node == BASE));
    let after = f.launch(id);
    assert!(
        after.node_token_hash.matches(&f.token),
        "a wake's advance still carries the first token"
    );
    assert_eq!((after.phase, after.state), (before.phase, before.state));
    assert_eq!(f.provider.calls_of(Call::Create).len(), 1);
    assert_eq!(f.leftovers(), (1, 1));
    // And again, as a renewal does a day later.
    reclaim(f.env(), &claim_again(10), &f.owner())
        .await
        .unwrap();
    assert_eq!(f.node.script().claims.len(), 3);
}

#[tokio::test]
async fn only_a_machine_that_is_up_and_the_launchs_own_is_claimed_again() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let claims = |f: &Fixture| f.node.script().claims.len();
    // Another member of the same account has no launch.
    let other = ClaimRequest {
        agent: "b".repeat(64),
        ..claim_again(9)
    };
    let stranger = reclaim(f.env(), &other, &f.owner()).await;
    assert_eq!(stranger, Err(Failed::NotFound));
    // A sleeping machine has no node to claim.
    sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    let Err(Failed::Launch(asleep)) = reclaim(f.env(), &claim_again(9), &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(asleep.code, Code::NodeUnreachable);
    assert_eq!(claims(&f), 1, "neither reached a node");
    // A client that restarted woke it without the launch: it is claimed,
    // and the launch is recorded as it was.
    f.provider.state().vms.get_mut(BASE).unwrap().status = VmStatus::Running;
    reclaim(f.env(), &claim_again(9), &f.owner()).await.unwrap();
    assert_eq!(claims(&f), 2);
    assert_eq!(f.launch(id).state, LaunchState::Sleeping);

    // A machine of the launch's name that is not the one it made.
    let f = Fixture::new();
    ready(&f).await;
    f.provider.state().vms.remove(BASE);
    f.provider.add_foreign(BASE, &"f".repeat(64));
    let Err(Failed::Launch(failure)) = reclaim(f.env(), &claim_again(9), &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(failure.code, Code::SlotConflict);
    assert_eq!(claims(&f), 1);
}

#[tokio::test]
async fn a_node_that_refuses_or_does_not_answer_leaves_the_launch_as_it_was() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let before = f.launch(id);
    f.node.script().answer = Some(None);
    let Err(Failed::Launch(failure)) = reclaim(f.env(), &claim_again(9), &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(
        (failure.phase, &failure.code, failure.launch),
        (Phase::Claim, &Code::ClaimRejected, Some(id))
    );
    assert!(failure.message.contains("`receipt`"));
    f.node.script().answer = None;
    f.provider.fail(Call::Claim, FakeFault::Timeout, 1);
    let Err(Failed::Launch(failure)) = reclaim(f.env(), &claim_again(9), &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(failure.code, Code::NodeUnreachable);
    let after = f.launch(id);
    assert_eq!((after.state, &after.body), (before.state, &before.body));
    assert!(
        f.provider.calls_of(Call::Destroy).is_empty(),
        "never undone"
    );
    // The next try goes through: nothing was left held.
    reclaim(f.env(), &claim_again(9), &f.owner()).await.unwrap();
}

#[tokio::test]
async fn invalid_reclaim_features_do_not_replace_the_ready_node() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let before = f.launch(id);
    f.node.script().answer = Some(Some(crate::provider::NodeAnswer {
        node_id: BASE.into(),
        build: crate::phases::tests::BUILD.into(),
        port: 8080,
        protocol: 2,
        sealed: 0,
        tools: Vec::new(),
        features: vec!["private value".into()],
    }));
    let Err(Failed::Launch(failure)) = reclaim(f.env(), &claim_again(9), &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(failure.code, Code::ClaimRejected);
    assert!(failure.message.contains("`features`"));
    assert!(!failure.message.contains("private value"));
    assert_eq!(f.launch(id).body, before.body);
}

#[tokio::test]
async fn reclaim_never_replays_a_superseded_launch_plan() {
    let mut f = Fixture::new();
    f.plan = Some(crate::wire::PlanAccess::Claude {
        access_token: "fixture".into(),
    });
    let id = ready(&f).await;
    reclaim(f.env(), &claim_again(2), &f.owner()).await.unwrap();
    for revision in ["1", "2"] {
        {
            let mut state = f.provider.state();
            let labels = &mut state.vms.get_mut(BASE).unwrap().labels;
            labels.insert("aura.model_revision".into(), revision.into());
            if revision == "2" {
                labels.remove("aura.plan");
            }
        }
        reclaim(f.env(), &claim_again(3), &f.owner()).await.unwrap();
    }
    assert_eq!(f.node.script().claim_plan_counts, [1, 1, 0, 0]);
    assert_eq!(f.launch(id).body.plan_templates.len(), 1);
}

#[tokio::test]
async fn invalid_model_revision_blocks_reclaim_before_exec() {
    let f = Fixture::new();
    ready(&f).await;
    let before = f.provider.calls_of(Call::Health);
    for invalid in ["0", "01", "-1", "broken", "18446744073709551616"] {
        f.provider
            .state()
            .vms
            .get_mut(BASE)
            .unwrap()
            .labels
            .insert("aura.model_revision".into(), invalid.into());
        let Err(Failed::Launch(failure)) = reclaim(f.env(), &claim_again(2), &f.owner()).await
        else {
            panic!("accepted {invalid}")
        };
        assert_eq!(failure.code, Code::SlotConflict);
    }
    assert_eq!(f.provider.calls_of(Call::Health), before);
    assert_eq!(f.node.script().claims.len(), 1);
}

#[tokio::test]
async fn reclaim_cannot_rotate_a_replacement_token() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let mut request = claim_again(9);
    request.expected_generation = Some("0".repeat(64));
    let result = reclaim(f.env(), &request, &f.owner()).await;
    assert_eq!(
        crate::phases::tests::refused(result).code,
        Code::SlotConflict
    );
    assert_eq!(f.node.script().claims.len(), 1);
    request.expected_generation = Some(f.launch(id).generation);
    assert!(reclaim(f.env(), &request, &f.owner()).await.is_ok());
    assert_eq!(f.node.script().claims.len(), 2);
}

#[tokio::test]
async fn lost_power_writes_are_reconciled_without_repeating_the_effect() {
    let f = Fixture::new();
    let id = ready(&f).await;
    f.store.fail("swap", 1);
    assert!(matches!(
        sleep(f.env(), id, &REQUEST, &f.owner()).await,
        Err(Failed::Store(_))
    ));
    assert_eq!(status(&f), VmStatus::Stopped);
    assert_eq!(
        sleep(f.env(), id, &REQUEST, &f.owner())
            .await
            .unwrap()
            .state,
        LaunchState::Sleeping
    );
    assert_eq!(f.provider.calls_of(Call::Hibernate).len(), 1);
    f.store.fail("swap", 1);
    assert!(matches!(
        wake(f.env(), &f.caller, id, &REQUEST, &f.owner()).await,
        Err(Failed::Store(_))
    ));
    wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .unwrap();
    assert_eq!(f.run(id).await.state, LaunchState::Ready);
    assert_eq!(f.provider.calls_of(Call::Start).len(), 1);
}

#[tokio::test]
async fn sleep_checks_a_stale_record_after_a_restart_and_a_lost_wake() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let sleep_now = || async { sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap() };
    sleep_now().await;
    // Starting the VM worked, but the API never received the reply.
    f.provider.fail(Call::Start, FakeFault::LostReply, 1);
    assert!(wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .is_err());
    assert_eq!(f.launch(id).state, LaunchState::Sleeping);
    assert_eq!(status(&f), VmStatus::Running);
    assert_eq!(sleep_now().await.state, LaunchState::Sleeping);
    assert_eq!(status(&f), VmStatus::Stopped);
    sleep_now().await;
    assert_eq!(f.provider.calls_of(Call::Hibernate).len(), 2);
    // A crashed hub may also have written the wake but lost its token.
    wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .unwrap();
    assert_eq!(sleep_now().await.state, LaunchState::Sleeping);
    assert_eq!(status(&f), VmStatus::Stopped);
    assert_eq!(f.run(id).await.state, LaunchState::Sleeping);
}

#[tokio::test]
async fn a_busy_lease_never_confirms_a_competing_action() {
    use crate::phases::{enroll, tests::refused};
    use crate::wire::EnrollRequest;

    let f = Fixture::new();
    let id = ready(&f).await;
    f.provider.fail(Call::Hibernate, FakeFault::Stall, 1);
    let owner = f.owner();
    let first = sleep(f.env(), id, &REQUEST, &owner);
    tokio::pin!(first);
    tokio::select! {
        _ = &mut first => panic!("expected hibernation to stall"),
        () = f.provider.stalled() => {}
    }
    assert_eq!(status(&f), VmStatus::Stopped);
    assert_eq!(f.launch(id).state, LaunchState::Ready);
    let request = EnrollRequest {
        protocol: 1,
        node_token: f.token.clone(),
    };
    for (result, phase) in [
        (
            wake(f.env(), &f.caller, id, &REQUEST, &f.owner()).await,
            Phase::Wake,
        ),
        (
            enroll(f.env(), id, &request, &f.owner()).await,
            Phase::Secure,
        ),
        (
            reclaim(f.env(), &claim_again(9), &f.owner()).await,
            Phase::Claim,
        ),
    ] {
        let error = refused(result);
        assert_eq!(error.code, Code::ServiceNotReady);
        assert_eq!((error.phase, error.launch), (phase, Some(id)));
    }
    assert!(f.provider.calls_of(Call::Start).is_empty());
    assert_eq!(f.provider.calls_of(Call::Enroll).len(), 1);
    assert_eq!(f.node.script().claims.len(), 1);
}

#[tokio::test]
async fn a_changed_domain_cannot_confirm_a_wake_or_receive_a_new_claim() {
    use crate::phases::tests::refused;

    let f = Fixture::new();
    let id = ready(&f).await;
    sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .unwrap();
    f.provider.state().vms.get_mut(BASE).unwrap().domain = "other.boxd.sh".into();
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Sleeping);
    assert_eq!(view.failure.unwrap().code, Code::SlotConflict);
    let claim = reclaim(f.env(), &claim_again(9), &f.owner()).await;
    assert_eq!(refused(claim).code, Code::SlotConflict);
    assert_eq!(f.node.script().claims.len(), 1);
    assert_eq!(f.leftovers(), (1, 1));
}

#[tokio::test]
async fn relabelled_machines_cannot_be_reclaimed_or_slept() {
    use crate::phases::tests::refused;

    let f = Fixture::new();
    let id = ready(&f).await;
    let original = f.provider.state().vms[BASE].clone();
    for field in [
        "name",
        "instance",
        "domain",
        "aura.agent",
        "aura.owner",
        "aura.user",
        "aura.role",
        "aura.install",
        "aura.release",
        "aura.build",
        "aura.commit",
        "aura.generation",
    ] {
        let mut machine = original.clone();
        match field {
            "name" => machine.name.push_str("-2"),
            "instance" => machine.instance.clear(),
            "domain" => machine.domain.clear(),
            label => {
                machine.labels.remove(label);
            }
        }
        f.provider.state().vms.insert(BASE.into(), machine);
        let claim = reclaim(f.env(), &claim_again(9), &f.owner()).await;
        if field == "domain" {
            assert_eq!(refused(claim).code, Code::NodeUnreachable);
            continue;
        }
        assert_eq!(refused(claim).code, Code::SlotConflict, "{field}");
        let result = sleep(f.env(), id, &REQUEST, &f.owner()).await;
        assert_eq!(refused(result).code, Code::SlotConflict, "{field}");
    }
    assert!(f.provider.calls_of(Call::Hibernate).is_empty());
    assert_eq!(f.node.script().claims.len(), 1);
    assert_eq!(f.launch(id).state, LaunchState::Ready);
}

#[tokio::test]
async fn a_legacy_destroy_during_wake_releases_the_member() {
    let f = Fixture::new();
    let id = ready(&f).await;
    sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .unwrap();
    f.provider.state().vms.clear();
    f.store.contents().rows.clear();
    let again = f.start_with(&f.request("key-2", 'a')).await.unwrap();
    assert_ne!(again.id, id);
    assert_eq!(f.launch(id).state, LaunchState::Failed);
    assert_eq!(f.run(again.id).await.state, LaunchState::ReadyServer);
    assert!(f.provider.calls_of(Call::Destroy).is_empty());
}
