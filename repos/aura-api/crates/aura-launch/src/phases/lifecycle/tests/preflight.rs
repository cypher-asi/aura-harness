//! A managed reclaim rotates the bearer once, only after the service
//! answers and the allocation and lease are still the ones we checked.
use super::*;
use crate::phases::tests::refused;

async fn in_state(f: &Fixture, state: LaunchState) -> Uuid {
    if state == LaunchState::ReadyServer {
        return f.launched().await.0;
    }
    let id = ready(f).await;
    if state != LaunchState::Ready {
        sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
        if state == LaunchState::Pending {
            wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
                .await
                .unwrap();
        } else {
            // A restarted client powered the VM on outside the launch.
            f.provider.state().vms.get_mut(BASE).unwrap().status = VmStatus::Running;
        }
    }
    id
}

#[tokio::test(start_paused = true)]
async fn every_eligible_state_waits_for_the_service_before_sending_a_token() {
    for state in [
        LaunchState::Ready,
        LaunchState::ReadyServer,
        LaunchState::Sleeping,
        LaunchState::Pending,
    ] {
        let f = Fixture::new();
        let id = in_state(&f, state).await;
        assert_eq!(f.launch(id).state, state);
        let mut request = claim_again(9);
        request.expected_generation = Some(f.launch(id).generation);
        let running = std::mem::take(&mut f.node.script().running);
        let owner = f.owner();
        let claim = reclaim(f.env(), &request, &owner);
        tokio::pin!(claim);
        tokio::select! {
            result = &mut claim => panic!("premature claim in {state:?}: {result:?}"),
            () = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
        }
        assert_eq!(f.provider.calls_of(Call::Claim).len(), 1);
        f.node.script().running = running;
        claim.await.unwrap();
        assert_eq!(f.provider.calls_of(Call::Claim).len(), 2);
        assert_eq!(f.provider.calls_of(Call::StartNode).len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_pending_wake_requires_the_generation_and_waits_for_the_existing_vm() {
    let f = Fixture::new();
    let id = ready(&f).await;
    sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    f.provider.state().boot_polls = 2;
    wake(f.env(), &f.caller, id, &REQUEST, &f.owner())
        .await
        .unwrap();
    let mut request = claim_again(9);
    assert!(matches!(
        reclaim(f.env(), &request, &f.owner()).await,
        Err(Failed::NotFound)
    ));
    request.expected_generation = Some(f.launch(id).generation);
    let view = reclaim(f.env(), &request, &f.owner()).await.unwrap();
    assert_eq!(view.state, LaunchState::Ready);
    assert_eq!(f.provider.calls_of(Call::Start).len(), 1);
    assert_eq!(f.provider.calls_of(Call::StartNode).len(), 1);
    assert_eq!(f.provider.calls_of(Call::Claim).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn service_timeout_never_rotates_a_token_or_restarts_the_member() {
    let f = Fixture::new();
    let id = ready(&f).await;
    f.node.script().running.clear();
    let began = tokio::time::Instant::now();
    let result = reclaim(f.env(), &claim_again(9), &f.owner()).await;
    let failure = refused(result);
    assert_eq!(failure.code, Code::NodeUnreachable);
    assert_eq!(failure.phase, Phase::Claim);
    assert_eq!(failure.launch, Some(id));
    assert_eq!(began.elapsed(), super::super::CLAIM_WAIT);
    assert_eq!(f.provider.calls_of(Call::Claim).len(), 1);
    assert_eq!(f.provider.calls_of(Call::StartNode).len(), 1);
    assert_eq!(f.launch(id).state, LaunchState::Ready);
}

#[tokio::test(start_paused = true)]
async fn a_changed_target_or_expired_or_superseded_lease_blocks_the_claim() {
    for change in ["target", "expired", "superseded"] {
        let f = Fixture::new();
        let id = ready(&f).await;
        f.provider.fail(Call::Health, FakeFault::Timeout, 1);
        let request = claim_again(9);
        let owner = f.owner();
        let claim = reclaim(f.env(), &request, &owner);
        tokio::pin!(claim);
        tokio::select! {
            result = &mut claim => panic!("premature claim: {result:?}"),
            () = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
        }
        let expected = match change {
            "target" => {
                f.provider.state().vms.get_mut(BASE).unwrap().domain = "other.boxd.sh".into();
                Code::SlotConflict
            }
            "expired" => {
                f.clock.advance_secs(61);
                Code::ServiceNotReady
            }
            _ => {
                f.store.contents().launches.get_mut(&id).unwrap().lease = None;
                Code::ServiceNotReady
            }
        };
        assert_eq!(refused(claim.await).code, expected);
        assert_eq!(f.provider.calls_of(Call::Claim).len(), 1);
    }
}

#[tokio::test]
async fn a_lost_claim_receipt_never_replays_the_mutation() {
    let f = Fixture::new();
    ready(&f).await;
    f.provider.fail(Call::Claim, FakeFault::LostReply, 1);
    let result = reclaim(f.env(), &claim_again(9), &f.owner()).await;
    assert_eq!(refused(result).code, Code::NodeUnreachable);
    assert_eq!(f.provider.calls_of(Call::Claim).len(), 2);
    assert_eq!(f.node.script().claims.len(), 2);
}
