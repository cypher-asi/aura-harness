//! Firing schedule ignitions: a tick every [`TICK`] while the app runs.
//!
//! # Invariants
//!
//! * Nothing fires while the app is closed. Fires missed meanwhile are
//!   coalesced by the workflow's catch-up rule: by default one run when
//!   the app opens if the latest miss is under an hour old; the rest are
//!   recorded as one `Missed` run.
//! * A workflow whose last run is still going isn't started again: that
//!   fire counts as missed.
//! * Only enabled workflows fire; disabling one forgets its next fire, so
//!   enabling it later doesn't catch up the time it was off.
//! * The store is only touched off the loop.

use super::{runs, Session};
use aura_core_workflows::{IgnitionFireKind, NodeKind, RunEvent, RunId, RunStatus, Workflow};
use aura_engine_workflows::{FireKind, Schedule};
use aura_store_db::workflows::ScheduleState;
use std::time::Duration;
use tracing::warn;

/// How often schedules are looked at.
pub(super) const TICK: Duration = Duration::from_secs(30);

/// Tick the schedules every [`TICK`] for as long as the app runs.
pub(super) fn spawn(session: Session) {
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(TICK);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            if let Err(error) = tick(&session, aura_core_types::time::now_ms()).await {
                warn!(error = %format!("{error:#}"), "Could not look at the workflow schedules");
            }
        }
    });
}

/// Look at every schedule at `now_ms`: fire what is due, record what was
/// missed, and note when each fires next.
pub(super) async fn tick(session: &Session, now_ms: u64) -> anyhow::Result<()> {
    let workflows = session.blocking(|store| Ok(store.list()?)).await?;
    let mut changed = false;
    for workflow in workflows {
        changed |= tick_one(session, &workflow, now_ms).await?;
    }
    if changed {
        super::requests::send_list(session).await?;
    }
    Ok(())
}

/// [`tick`] for one workflow; whether its schedule state changed.
async fn tick_one(session: &Session, workflow: &Workflow, now_ms: u64) -> anyhow::Result<bool> {
    let Some((cron, timezone, catch_up)) = schedule_of(workflow) else {
        return Ok(false);
    };
    let id = workflow.id.clone();
    let state = session
        .blocking(move |store| Ok(store.schedule(&id)?))
        .await?;
    if !workflow.enabled {
        if state.next_fire_ms.is_none() {
            return Ok(false);
        }
        set(
            session,
            workflow,
            ScheduleState {
                next_fire_ms: None,
                ..state
            },
        )
        .await?;
        return Ok(true);
    }
    let schedule = match Schedule::new(&cron, timezone.as_deref()) {
        Ok(schedule) => schedule,
        Err(why) => {
            warn!(workflow = %workflow.id, %why, "A workflow's schedule doesn't parse");
            return Ok(false);
        }
    };
    let tick = schedule.tick(state.next_fire_ms, now_ms, catch_up);
    let fired = fire(session, workflow, tick.fire, tick.missed, now_ms).await?;
    let next = ScheduleState {
        last_fired_ms: if fired {
            Some(now_ms)
        } else {
            state.last_fired_ms
        },
        next_fire_ms: tick.next_ms,
    };
    if next == state {
        return Ok(false);
    }
    set(session, workflow, next).await?;
    Ok(true)
}

/// The schedule of `workflow`'s ignition, if it has one.
fn schedule_of(
    workflow: &Workflow,
) -> Option<(String, Option<String>, aura_core_workflows::CatchUp)> {
    workflow
        .graph
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            NodeKind::Ignition(aura_core_workflows::Ignition::Schedule {
                cron,
                timezone,
                catch_up,
            }) => Some((cron.clone(), timezone.clone(), *catch_up)),
            _ => None,
        })
}

/// Start a run when `fire` says so and none is going, and record what was
/// missed. Returns whether a run started.
async fn fire(
    session: &Session,
    workflow: &Workflow,
    fire: Option<FireKind>,
    mut missed: u32,
    now_ms: u64,
) -> anyhow::Result<bool> {
    let mut started = false;
    if let Some(kind) = fire {
        let id = workflow.id.clone();
        let last = session
            .blocking(move |store| Ok(store.runs(&id, None, 1)?))
            .await?;
        let busy = last
            .first()
            .is_some_and(|run| run.status == RunStatus::Running);
        let valid = workflow.graph.validate().is_ok();
        if busy || !valid {
            missed += 1;
        } else {
            let fired_by = match kind {
                FireKind::OnTime => IgnitionFireKind::Schedule,
                FireKind::CatchUp => IgnitionFireKind::CatchUp,
            };
            let payload = serde_json::json!({ "scheduled_at_ms": now_ms, "missed": missed });
            runs::start(session, &session.hub, workflow.clone(), fired_by, payload)?;
            started = true;
        }
    }
    if missed > 0 {
        record_missed(session, workflow, now_ms).await?;
    }
    Ok(started)
}

/// Record a `Missed` run of `workflow` for the fires it didn't run.
async fn record_missed(session: &Session, workflow: &Workflow, now_ms: u64) -> anyhow::Result<()> {
    let events = vec![
        RunEvent::Started {
            run_id: RunId::new(format!("missed-{}", uuid::Uuid::new_v4().simple()))?,
            workflow_id: workflow.id.clone(),
            version: workflow.version,
            fired_by: IgnitionFireKind::Schedule,
            at_ms: now_ms,
        },
        RunEvent::Finished {
            status: RunStatus::Missed,
            at_ms: now_ms,
        },
    ];
    session
        .blocking(move |store| Ok(store.record(&events, 0)?))
        .await?;
    Ok(())
}

async fn set(session: &Session, workflow: &Workflow, state: ScheduleState) -> anyhow::Result<()> {
    let id = workflow.id.clone();
    session
        .blocking(move |store| Ok(store.set_schedule(&id, state)?))
        .await
}
