//! Members whose work is finished stay finished: out of the factory's
//! flow and out of plan mode, also after a restart. The bug: a task the
//! model answered without a plan and without a question left its member
//! "planning" for good, so its next turn, and every reopen, put it back
//! in plan mode.

use super::factory_restart::{settle_restore, ship_ready};
use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::inbox as owed;
use crate::event_loop::subagents::lock;
use aura_ui::{ApprovalLevel, PermissionMode};

/// A task the scripted model answers with plain text, no plan, no
/// question ([`super::fixture`]'s "Done.").
const ANSWERED: &str = "Note the footer's colours in the README";

/// Handle every turn of `member` until it has nothing left to do.
pub(super) async fn run_out(
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    member: AgentId,
) {
    while state.hub.is_running(member) {
        let finished = next_done(done).await;
        handle_work_done(state, finished).await;
    }
}

#[tokio::test]
async fn a_task_finished_without_a_plan_leaves_plan_mode_and_the_flow() {
    let (fixture, _commands) = fixture();
    let origin = tempfile::tempdir().unwrap();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    ship_ready(&fixture.workspace, origin.path());
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let allowed = Permissions::new(PermissionMode::Agent, ApprovalLevel::Yolo);
    state.hub.set_permissions(member, allowed);
    owed::restore_saved(&mut state).await;

    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), ANSWERED).await;
    let assignment = notices.try_recv().unwrap();
    notices::handle_notice(&mut state, assignment).await;
    assert_eq!(
        state.hub.mode_of(member),
        PermissionMode::Plan,
        "it plans first"
    );
    run_out(&mut state, &mut done, member).await;

    assert_eq!(
        state.hub.factory_flows.stage(member),
        None,
        "a task that needed no plan is done"
    );
    assert_ne!(
        state.hub.mode_of(member),
        PermissionMode::Plan,
        "and its member is out of plan mode"
    );
    assert_eq!(state.hub.inbox.owed_by(member), 0, "its report went out");
}

#[tokio::test]
async fn a_member_whose_task_is_done_moves_to_the_channels_archive() {
    let (fixture, mut commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let allowed = Permissions::new(PermissionMode::Agent, ApprovalLevel::Yolo);
    state.hub.set_permissions(member, allowed);
    owed::restore_saved(&mut state).await;

    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), ANSWERED).await;
    let assignment = notices.try_recv().unwrap();
    notices::handle_notice(&mut state, assignment).await;
    run_out(&mut state, &mut done, member).await;

    assert_eq!(state.hub.inbox.owed_by(member), 0, "its report went out");
    assert!(
        lock(&state.hub.registry).find(member).unwrap().archived,
        "then it was archived: its task is done"
    );
    assert!(!state.hub.is_running(member), "nothing started after");
    archived_before_report(&fixture, coordinator).await;
    let summaries = crate::event_loop::channels::channel_summaries(&state.hub)
        .await
        .unwrap();
    let listed = |members: &[aura_ui::events::AgentSummary]| {
        members.iter().any(|row| row.id == member.to_hex())
    };
    assert!(!listed(&summaries[0].members));
    assert!(listed(&summaries[0].archived_members), "under ARCHIVE");
    let shown = drain(&mut commands);
    assert!(shown.iter().any(|(_, c)| matches!(
        c,
        UiCommand::ShowMessage(m) if m.content == crate::event_loop::agents::ARCHIVED_DONE
    )));
}

#[tokio::test]
async fn an_archived_member_that_work_comes_for_is_back_before_it_runs() {
    let (fixture, mut commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let allowed = Permissions::new(PermissionMode::Agent, ApprovalLevel::Yolo);
    state.hub.set_permissions(member, allowed);
    owed::restore_saved(&mut state).await;
    // Archived once its push went to the merge queue, which then found it
    // conflicts with main.
    lock(&state.hub.registry).archive(member).unwrap();
    let conflict = notices::Notice {
        to: member,
        shown: "q806 would conflict with main".into(),
        prompt: "Your branch conflicts with main: rebase it and push again.".into(),
        inbox: None,
        topic: Some("merge-queue:aura/member".into()),
        urgent: false,
    };
    notices::handle_notice(&mut state, conflict).await;

    assert!(
        !lock(&state.hub.registry).find(member).unwrap().archived,
        "it is back from the Archive"
    );
    assert!(state.hub.is_running(member), "and its work runs");
    run_out(&mut state, &mut done, member).await;
    let summaries = crate::event_loop::channels::channel_summaries(&state.hub)
        .await
        .unwrap();
    assert!(summaries[0]
        .members
        .iter()
        .any(|row| row.id == member.to_hex()));
    let shown = drain(&mut commands);
    assert!(shown.iter().any(|(_, c)| matches!(
        c,
        UiCommand::ShowMessage(m) if m.content == crate::event_loop::agents::BACK_FOR_WORK
    )));
}

#[tokio::test]
async fn an_archived_member_whose_machine_has_a_turn_under_way_is_back_before_the_hub_starts() {
    use crate::cloud::hub::{PlacedAgent, TurnMark};
    use aura_engine_cloud::hub::test_support as hooks;
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    lock(&state.hub.registry).archive(member).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(RocksStore::open(dir.path().join("db"), false).unwrap());
    let hub = crate::cloud::CloudHub::new(
        aura_config::CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(aura_engine_cloud::FakeProvider::new()),
        aura_engine_cloud::snapshots::AuraBinary::Installed,
    )
    .unwrap();
    let mark = TurnMark {
        run_id: "run-1".into(),
        started_ms: 1,
        head: 0,
        label: "Resolve the conflict with main".into(),
        model: None,
        titled: false,
    };
    let placed = PlacedAgent {
        zns: "0://member".into(),
        name: "eng".into(),
        code: None,
        project: "p1".into(),
        project_dir: dir.path().join("project"),
        machine: "aura-rus263-efda".into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: Some(mark),
        slept_ms: None,
    };
    hooks::insert_placement(&hub, member.to_hex(), placed);

    crate::event_loop::cloud::follow::bring_back_archived(&state, &hub).await;

    assert!(
        !lock(&state.hub.registry).find(member).unwrap().archived,
        "back, so the hub's start keeps its machine"
    );
}

#[tokio::test]
async fn a_member_whose_task_is_open_or_was_typed_is_not_archived() {
    use crate::event_loop::agents::archive_finished;
    use crate::event_loop::factory::flow::TurnEnd;
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    let unshipped = TurnEnd {
        ok: true,
        wrote_plan: None,
        shipped: false,
        asked: false,
    };
    let shipped = TurnEnd {
        shipped: true,
        ..unshipped
    };
    let flows = &state.hub.factory_flows;
    // A task the user typed into its chat, built and shipped.
    flows.assign(member);
    flows.build_unplanned(member);
    flows.turn_ended(member, shipped);
    assert!(!archive_finished(&mut state, member).await, "typed");

    // A task handed out to it, built but not shipped: the work waits.
    let flows = &state.hub.factory_flows;
    flows.hand_out(member);
    flows.build_unplanned(member);
    flows.turn_ended(member, unshipped);
    assert!(!archive_finished(&mut state, member).await, "unshipped");

    // Done, but another assignment waits for it.
    state.hub.factory_flows.turn_ended(member, shipped);
    assign_footer_asking(&fixture, coordinator, &code(&fixture, member), ANSWERED).await;
    assert!(!archive_finished(&mut state, member).await, "owes a report");
    assert!(!lock(&state.hub.registry).find(member).unwrap().archived);
}

#[tokio::test]
async fn a_finished_member_saved_as_planning_is_not_put_back_in_plan_mode() {
    use crate::event_loop::factory::flow::{FlowRecord, Stage};
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    // The app starts and the inbox finds its file, as every run's does.
    owed::restore_saved(&mut state).await;
    // An earlier build saved this member as planning, its turn over and
    // nothing owed: its task ended though the stage never did.
    state.hub.factory_flows.restore(&[FlowRecord {
        agent: member,
        stage: Stage::Planning,
        plan: None,
        prompt: Some("old task".into()),
        pending: false,
        handed_out: false,
        review: None,
    }]);
    owed::save_now(&state).await;
    let restored = settle_restore(&mut state, member).await;

    assert!(
        restored.queued_agents().is_empty(),
        "no planning turn queued"
    );
    assert_eq!(
        state.hub.factory_flows.stage(member),
        None,
        "the stale stage is gone"
    );
    assert_ne!(state.hub.mode_of(member), PermissionMode::Plan);
}

#[tokio::test]
async fn a_planning_member_whose_work_is_given_up_leaves_plan_mode() {
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let hub = &fixture.hub;
    hub.factory_flows.assign(member);
    assert!(hub.factory_flows.begin(member).is_some(), "it plans");
    let plan = Permissions::new(PermissionMode::Plan, ApprovalLevel::Yolo);
    hub.set_permissions(member, plan);

    // Its start failed, or it stalled: nothing will plan again.
    crate::event_loop::factory::hooks::give_up_flow(hub, member).await;
    assert_eq!(hub.factory_flows.stage(member), None);
    assert_ne!(
        hub.mode_of(member),
        PermissionMode::Plan,
        "out of plan mode"
    );
}

fn finish_handed_out(hub: &AgentHub, member: AgentId) {
    use crate::event_loop::factory::flow::TurnEnd;
    hub.factory_flows.hand_out(member);
    hub.factory_flows.begin(member);
    hub.factory_flows.turn_ended(
        member,
        TurnEnd {
            ok: true,
            wrote_plan: None,
            shipped: false,
            asked: false,
        },
    );
}

#[tokio::test]
async fn deferred_parent_retries_only_after_the_descendants_turn_and_task_have_settled() {
    use crate::event_loop::agents::{archive_finished, retry_finished};
    let (fixture, _commands) = fixture();
    let parent = fixture.second;
    let hub = &fixture.hub;
    let zns = lock_registry_agent(&fixture, parent).zns_id;
    let child = lock(&hub.registry)
        .create_child("child", &zns, None)
        .unwrap()
        .agent_id();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    finish_handed_out(hub, parent);
    lock(&hub.machine_working).insert(child);
    assert!(!archive_finished(&mut state, parent).await);
    hub.factory.tasks.begin_request(
        child,
        fixture.workspace.clone(),
        "child",
        "review",
        None,
        false,
    );
    lock(&hub.machine_working).remove(&child);
    retry_finished(&mut state).await;
    assert!(!lock(&hub.registry).find(parent).unwrap().archived);
    hub.factory
        .tasks
        .end_request(child, |_| aura_ui::events::TaskState::Completed, None)
        .await;
    retry_finished(&mut state).await;
    assert!(lock(&hub.registry).find(parent).unwrap().archived);
    assert!(hub.factory_flows.pending_finished().is_empty());
}

#[tokio::test]
async fn finishing_a_parent_does_not_retire_a_nested_lead() {
    let (fixture, _commands) = fixture();
    let parent = fixture.second;
    let zns = lock_registry_agent(&fixture, parent).zns_id;
    lock(&fixture.hub.registry)
        .create_instance(crate::agent_definitions::LEAD_DEFINITION, Some(zns))
        .unwrap();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    finish_handed_out(&state.hub, parent);
    assert!(!crate::event_loop::agents::archive_finished(&mut state, parent).await);
    assert!(!lock(&state.hub.registry).find(parent).unwrap().archived);
}

#[tokio::test]
async fn restart_rechecks_a_member_without_reusing_a_ticket_or_losing_work() {
    use crate::event_loop::agents::retry_finished;
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    let hub = &fixture.hub;
    finish_handed_out(hub, member);
    assert!(hub.factory_flows.defer_finished(member));
    let ticket = hub.factory_flows.begin_check(member, vec![member]).unwrap();
    owed::save_now(&state).await;
    settle_restore(&mut state, member).await;
    assert_eq!(hub.factory_flows.end_check(member, ticket, true), None);
    lock(&hub.machine_working).insert(member);
    retry_finished(&mut state).await;
    assert!(!lock(&hub.registry).find(member).unwrap().archived);
    lock(&hub.machine_working).remove(&member);
    retry_finished(&mut state).await;
    assert!(lock(&hub.registry).find(member).unwrap().archived);
}

fn allow_claim(fake: &aura_engine_cloud::FakeProvider) {
    use aura_core_protocol::cloud::{NodeClaim, NODE_PROTOCOL};
    use aura_engine_cloud::ExecOutput;
    fake.on_exec(Arc::new(|_, command, stdin| {
        assert_eq!(command, aura_engine_cloud::fleet::CLAIM_COMMAND);
        let claim: NodeClaim = serde_json::from_slice(stdin.unwrap()).unwrap();
        ExecOutput {
            stdout: serde_json::to_vec(&serde_json::json!({
                "node_id": claim.node_id, "port": 8080, "sealed": 0,
                "protocol": NODE_PROTOCOL, "tools": ["git_ship"],
            }))
            .unwrap(),
            ..ExecOutput::default()
        }
    }));
}

#[tokio::test]
async fn restored_completion_waits_for_a_normal_wake_and_claim_without_polling_the_node() {
    use crate::event_loop::{agents::retry_finished, checkpoints};
    use aura_engine_cloud::MachineStatus;

    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let dir = tempfile::tempdir().unwrap();
    let asleep = Some(MachineStatus::Hibernated);
    let (cloud, fake) = super::cancelled_starts::placed_fixture(member, dir.path(), asleep).await;
    let hub = &fixture.hub;
    checkpoints::attach_cloud(hub, &cloud);
    hub.factory_flows.restore_finished(member);
    let calls = fake.calls();
    for _ in 0..3 {
        retry_finished(&mut state).await;
        assert_eq!(hub.factory_flows.pending_finished(), [member]);
    }
    assert_eq!(fake.calls(), calls);
    assert!(!lock(&hub.registry).find(member).unwrap().archived);
    assert!(checkpoints::work_json(hub, member).is_none());

    let hex = member.to_hex();
    let machine = cloud.fleet().view(&hex).unwrap().machine.name;
    fake.set_status(&machine, MachineStatus::Running);
    assert_eq!(cloud.fleet().poll().await, std::slice::from_ref(&hex));
    retry_finished(&mut state).await;
    tokio::task::yield_now().await;
    assert!(checkpoints::work_json(hub, member).is_some());
    retry_finished(&mut state).await;
    assert_eq!(hub.factory_flows.pending_finished(), [member]);
    assert!(fake.calls_matching("Exec(").is_empty());
    allow_claim(&fake);
    cloud.fleet().ensure_awake(&hex).await.unwrap();
    retry_finished(&mut state).await;
    assert!(hub.factory_flows.pending_finished().is_empty(), "checking");
    assert_eq!(hub.factory_flows.archive_intents(), [hex]);
    assert!(!lock(&hub.registry).find(member).unwrap().archived);
}

#[tokio::test]
async fn older_desktop_recovers_only_a_finished_assignment_with_no_newer_work() {
    use crate::event_loop::agents::retry_finished;
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let hub = &fixture.hub;
    let file = lock(&hub.registry).data_dir().join(owed::SAVED_FILE);
    let mut saved = serde_json::json!({"version":2,"owed":[],"queued":[],"outbox":[],"running":[],
        "threads":{"reports":[[member.to_hex(),true,"done"]],"finished":[[member.to_hex(),"job","brief"]]},
        "archives":[]});
    for key in ["archives", "parked", "failed", "legacy"] {
        saved["threads"]["reports"][0][1] = serde_json::json!(key != "failed");
        if key == "parked" {
            saved["parked"] = serde_json::json!([member.to_hex()]);
        }
        tokio::fs::write(&file, saved.to_string()).await.unwrap();
        settle_restore(&mut state, member).await;
        retry_finished(&mut state).await;
        assert_eq!(
            lock(&hub.registry).find(member).unwrap().archived,
            key == "legacy",
            "{key}"
        );
        saved.as_object_mut().unwrap().remove(key);
    }
}

/// The member is gone but the coordinator has not drained the report yet.
async fn archived_before_report(fixture: &Fixture, coordinator: AgentId) {
    use aura_exec_tools::{AgentControlHook, AgentMessage};
    let link = owed::HubLink::default();
    link.set(&fixture.hub);
    let hooks = owed::PeerHooks::new(link, coordinator, None);
    let started = std::time::Instant::now();
    let worker = code(fixture, fixture.second);
    let reason = hooks
        .deliver_message(AgentMessage::new(&worker, "Did it ship?"))
        .await
        .unwrap_err();
    eprintln!("archive receipt {:?}: {reason}", started.elapsed());
    assert!(reason.contains("archived") && reason.contains("Done."));
}
