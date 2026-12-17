//! Interrupt anywhere: for every provider call a launch makes, lose its
//! reply, or kill the request while it waits, and carry on as the client
//! and the next request would. Each launch ends `ready_server` with exactly
//! one machine and one reservation, or `failed` with neither. This one
//! loop covers the old "unknown outcome" reservations and orphan machines.

use super::{refused, well_formed, Fixture};
use crate::fake::FakeFault;
use crate::phases::{Failed, LEASE_MS};
use crate::provider::GENERATION;
use crate::wire::{LaunchState, LaunchView, PlanAccess};
use std::future::Future;
use uuid::Uuid;

/// `call`'s result, or `None` when it stalled and was dropped, as a killed
/// function is.
async fn killable<T>(f: &Fixture, call: impl Future<Output = T>) -> Option<T> {
    tokio::select! {
        out = call => Some(out),
        () = f.provider.stalled() => None,
    }
}

fn with_plan(plan: bool) -> Fixture {
    let mut f = Fixture::new();
    if plan {
        f.plan = Some(PlanAccess::Claude {
            access_token: "plan-access".into(),
        });
    }
    f
}

/// How many provider calls a launch makes when nothing goes wrong, through
/// to a cancel that cleans it.
async fn calls_of_a_clean_launch(plan: bool) -> usize {
    let f = with_plan(plan);
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    f.cancel(id).await.unwrap();
    let calls = f.provider.state().calls.len();
    calls
}

/// Start like a client: a killed start is started again with its key.
async fn start(f: &Fixture) -> Option<Uuid> {
    for _ in 0..10 {
        match killable(f, f.start()).await {
            Some(Ok(view)) => return Some(view.id),
            Some(Err(Failed::Launch(failure))) => {
                well_formed(&failure);
                assert_eq!(f.leftovers(), (0, 0), "refused with something made");
                return None;
            }
            Some(Err(other)) => panic!("start failed: {other:?}"),
            None => f.clock.advance_ms(LEASE_MS + 1),
        }
    }
    panic!("start never finished");
}

/// Advance like a client until the server phases end; a killed advance
/// leaves its lease to expire.
async fn drive(f: &Fixture, id: Uuid) -> LaunchView {
    for _ in 0..300 {
        match killable(f, f.advance(id)).await {
            None => f.clock.advance_ms(LEASE_MS + 1),
            Some(Ok(view)) if !under_way(&view) => return view,
            Some(Ok(view)) => f.clock.advance_secs(view.retry_after.unwrap_or(0).max(1)),
            Some(Err(error)) => panic!("advance failed: {error:?}"),
        }
    }
    panic!("never settled: {:?}", f.launch(id));
}

fn under_way(view: &LaunchView) -> bool {
    matches!(
        view.state,
        LaunchState::Running | LaunchState::Pending | LaunchState::CleanupPending
    )
}

fn check_end(f: &Fixture, id: Uuid, view: &LaunchView, at: usize, fault: FakeFault) {
    let launch = f.launch(id);
    match view.state {
        LaunchState::ReadyServer => {
            assert_eq!(
                f.leftovers(),
                (1, 1),
                "call {at} {fault:?}: one machine, one row"
            );
            let vms = &f.provider.state().vms;
            let vm = vms.values().next().expect("the machine");
            assert_eq!(vm.labels.get(GENERATION), Some(&launch.generation));
            assert_eq!(launch.instance.as_deref(), Some(vm.instance.as_str()));
        }
        LaunchState::Failed => {
            assert_eq!(f.leftovers(), (0, 0), "call {at} {fault:?}: nothing left");
            well_formed(launch.body.failure.as_ref().expect("the headline"));
        }
        other => panic!("call {at} {fault:?}: ended {other:?}"),
    }
}

async fn interrupt_every_call(plan: bool) {
    let calls = calls_of_a_clean_launch(plan).await;
    for at in 0..calls {
        for fault in [FakeFault::LostReply, FakeFault::Stall] {
            let f = with_plan(plan);
            f.provider.fail_call(at, fault);
            let Some(id) = start(&f).await else {
                continue;
            };
            let view = drive(&f, id).await;
            check_end(&f, id, &view, at, fault);
            // A launch that got to ready is cancelled cleanly too.
            if view.state == LaunchState::ReadyServer {
                let view = match killable(&f, f.cancel(id)).await {
                    Some(Ok(view)) if !under_way(&view) => view,
                    Some(Ok(_)) => drive(&f, id).await,
                    Some(Err(error)) => panic!("cancel failed: {error:?}"),
                    // Killed mid-cleanup: the next request finishes it.
                    None => {
                        f.clock.advance_ms(LEASE_MS + 1);
                        drive(&f, id).await
                    }
                };
                assert_eq!(view.state, LaunchState::Failed, "call {at} {fault:?}");
                assert_eq!(f.leftovers(), (0, 0), "call {at} {fault:?}");
            }
        }
    }
}

#[tokio::test]
async fn interrupting_any_call_ends_ready_or_clean() {
    interrupt_every_call(false).await;
}

#[tokio::test]
async fn interrupting_any_call_with_a_plan_ends_ready_or_clean() {
    interrupt_every_call(true).await;
}

#[tokio::test]
async fn a_refused_start_makes_nothing() {
    let mut f = Fixture::new();
    f.prerequisites.schema = 11;
    let refusal = refused(f.start().await);
    assert_eq!(refusal.launch, None);
    assert_eq!(f.leftovers(), (0, 0));
    assert!(f.store.contents().launches.is_empty());
}
