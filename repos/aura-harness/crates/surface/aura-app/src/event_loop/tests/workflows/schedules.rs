//! Schedules and the catch-up rule.

use super::*;

#[tokio::test]
async fn a_schedule_missed_while_closed_runs_once_on_reopen_and_records_the_rest() {
    use aura_core_workflows::RunStatus;
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let id = saved_two_steps(&mut state, &links, &mut commands, "Hourly").await;
    let store = state.hub.workflows.store.clone().unwrap();
    let hour = 60 * 60 * 1000;
    make_hourly(&store, &id, hour);
    let session = crate::event_loop::workflows::test_session(&state);
    crate::event_loop::workflows::test_tick(&session, 15 * hour + 20 * 60_000)
        .await
        .unwrap();

    // The catch-up run records its start on its own task.
    let runs = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let runs = store.runs(&id, None, 10).unwrap();
            if runs.len() >= 2 {
                break runs;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the catch-up run starts");
    let kinds: Vec<(aura_core_workflows::IgnitionFireKind, RunStatus)> =
        runs.iter().map(|r| (r.fired_by, r.status)).collect();
    assert!(
        kinds.contains(&(
            aura_core_workflows::IgnitionFireKind::CatchUp,
            RunStatus::Running
        )),
        "{kinds:?}"
    );
    assert!(
        kinds.iter().any(|(_, s)| *s == RunStatus::Missed),
        "{kinds:?}"
    );
    assert_eq!(runs.len(), 2, "one catch-up and one record of the misses");
    assert_eq!(store.schedule(&id).unwrap().next_fire_ms, Some(16 * hour));

    store.edit(&id, 2, |w| w.enabled = false).unwrap();
    crate::event_loop::workflows::test_tick(&session, 16 * hour + 1)
        .await
        .unwrap();
    assert_eq!(
        store.schedule(&id).unwrap().next_fire_ms,
        None,
        "disabling forgets the next fire"
    );
}

/// Make `id` enabled and fire hourly in UTC, due at 10:00, catching up
/// misses within an hour.
fn make_hourly(store: &aura_store_db::workflows::WorkflowStore, id: &WorkflowId, hour: u64) {
    use aura_core_workflows::{CatchUp, Ignition, NodeKind};
    store
        .edit(id, 1, |w| {
            w.enabled = true;
            w.graph.nodes[0].kind = NodeKind::Ignition(Ignition::Schedule {
                cron: "0 * * * *".into(),
                timezone: Some("UTC".into()),
                catch_up: CatchUp::RunOnce { within_ms: hour },
            });
        })
        .unwrap();
    // Due at 10:00, the app opens again at 15:20.
    let state_row = aura_store_db::workflows::ScheduleState {
        last_fired_ms: None,
        next_fire_ms: Some(10 * hour),
    };
    store.set_schedule(id, state_row).unwrap();
}

#[tokio::test]
async fn a_schedule_in_an_unknown_time_zone_is_refused_when_saved() {
    use aura_core_workflows::{CatchUp, Ignition, NodeKind};
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let id = saved_two_steps(&mut state, &links, &mut commands, "Zoned").await;
    let _ = updates(&mut commands);
    let store = state.hub.workflows.store.clone().unwrap();
    let mut graph = store.get(&id).unwrap().unwrap().graph;
    graph.nodes[0].kind = NodeKind::Ignition(Ignition::Schedule {
        cron: "0 9 * * *".into(),
        timezone: Some("Mars/Olympus".into()),
        catch_up: CatchUp::default(),
    });
    let save = R::SaveGraph {
        id: id.clone(),
        base_version: WorkflowVersion(2),
        graph,
    };
    ask(&mut state, &links, save).await;
    let sent = updates(&mut commands);
    let [U::ActionFailed {
        id: Some(refused),
        message,
    }] = sent.as_slice()
    else {
        panic!("expected one ActionFailed, got {sent:?}");
    };
    assert_eq!(*refused, id);
    assert!(
        message.contains("Mars/Olympus") && message.contains("IANA"),
        "{message}"
    );
    assert_eq!(
        store.get(&id).unwrap().unwrap().version,
        WorkflowVersion(2),
        "nothing stored"
    );
}
