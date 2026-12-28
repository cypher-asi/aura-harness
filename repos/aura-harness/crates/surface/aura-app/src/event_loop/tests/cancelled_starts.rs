//! A coordinator stops, archives or takes back the only work of a member
//! still starting, at any step of its start: the start is cancelled, the
//! member no longer shows as starting, nothing it was sent runs, and a
//! start that ends as the cancel comes (done, failed or placed) never
//! starts its first turn. What a placed start made is let go.

use super::inbox::{assign_footer, channel_with_member, code};
use super::*;
use crate::cloud::hub::test_support as hooks;
use crate::cloud::hub::PlacedAgent;
use crate::cloud::CloudHub;
use crate::event_loop::agents::handle_member_ask;
use crate::event_loop::coordinator_view::members::{MemberAction, MemberAsk};
use crate::event_loop::inbox::{assign, AssignArgs};
use aura_engine_cloud::{BootStage, ExecOutput, FakeProvider, MachineInfo, MachineStatus};
use aura_store_db::NewChannel;
use tokio::sync::oneshot;

/// The machine a placed start got.
pub(super) const MACHINE: &str = "aura-eng9-1efc";

/// Do `action` to `member` as `coordinator`. Returns its outcome.
async fn act(
    state: &mut LoopState<'_>,
    coordinator: AgentId,
    action: MemberAction,
    member: AgentId,
) -> Result<String, String> {
    let (reply, answer) = oneshot::channel();
    let ask = MemberAsk {
        action,
        by: coordinator,
        members: vec![member],
        reason: Some("the user said to stop them all".to_string()),
        reply,
    };
    handle_member_ask(state, ask).await;
    answer.await.unwrap().remove(0)
}

/// Assign the footer to `member`, which waits in its queue while it
/// starts.
async fn queue_footer(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    notices: &mut tokio::sync::mpsc::UnboundedReceiver<notices::Notice>,
    (coordinator, member): (AgentId, AgentId),
) {
    assign_footer(fixture, coordinator, &code(fixture, member)).await;
    notices::handle_notice(state, notices.try_recv().unwrap()).await;
    assert_eq!(state.queued.len(member), 1, "it waits for the start");
}

/// That `member` was stopped mid-start: neither starting nor at a step,
/// nothing queued or owed, its coordinator told nothing.
fn assert_cancelled(
    state: &LoopState<'_>,
    notices: &mut tokio::sync::mpsc::UnboundedReceiver<notices::Notice>,
    member: AgentId,
) {
    assert!(!state.hub.status.is_starting(member));
    assert!(state.hub.status.start_step(member).is_none());
    let row = state.hub.member_rows().remove(&member).unwrap();
    assert!(!row.starting && row.start_step.is_none(), "{row:?}");
    assert_eq!(state.queued.len(member), 0);
    assert_eq!(state.hub.inbox.owed_by(member), 0);
    assert!(notices.try_recv().is_err(), "no report for the coordinator");
}

/// That settling `member`'s ended start ran nothing and failed nothing.
async fn assert_settles_to_nothing(state: &mut LoopState<'_>, member: AgentId) {
    cloud::handle_ended(state, cloud::Ended::Move(member)).await;
    assert!(!state.hub.is_working(member), "no first turn");
    assert!(state.hub.status.failure(member).is_none());
    assert!(!state.hub.recovery.is_held(member));
    assert!(!state.cloud.start_holds(member));
}

#[tokio::test]
async fn a_member_stopped_at_each_step_of_its_start_never_starts() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let steps = [
        BootStage::Plans,
        BootStage::Repo,
        BootStage::Snapshot,
        BootStage::Quota,
        BootStage::Create,
        BootStage::Configure,
        BootStage::Claim,
        BootStage::SyncFiles,
        BootStage::ImportRecord,
    ];
    for step in steps {
        let token = state.cloud.begin_test_start(&state.hub, member);
        let now = aura_core_types::time::now_ms();
        state
            .hub
            .status
            .start_stage(member, (step.key(), step.label()), now);
        let shown = state.hub.member_rows().remove(&member).unwrap();
        assert!(shown.starting && shown.start_step.is_some(), "{step:?}");
        queue_footer(&fixture, &mut state, &mut notices, (coordinator, member)).await;

        let stopped = act(&mut state, coordinator, MemberAction::Stop, member).await;
        let said = stopped.unwrap_or_else(|why| panic!("{step:?}: {why}"));
        assert!(said.contains("its start was cancelled"), "{said}");
        assert!(token.is_cancelled(), "{step:?}: the placing stops");
        assert_cancelled(&state, &mut notices, member);
        assert_settles_to_nothing(&mut state, member).await;
    }
    let again = act(&mut state, coordinator, MemberAction::Stop, member).await;
    assert_eq!(again, Err("it isn't working".to_string()));
}

#[tokio::test]
async fn ui_cancel_blocks_stale_start_and_retry_after_restart() {
    let (fixture, _commands) = fixture();
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    crate::event_loop::inbox::restore_saved(&mut state).await;
    let start = state.cloud.begin_test_start(&state.hub, member);
    handle_ui_event(&mut state, UiEvent::Cancel(member.to_hex()), &links).await;
    assert!(start.is_cancelled());
    assert_settles_to_nothing(&mut state, member).await;
    let resume = super::inbox_restart::restart(&mut state, &mut notices).await;
    crate::event_loop::inbox::resume_saved(&mut state, resume).await;
    assert!(state.hub.inbox.is_stopped(member));
    assert!(
        !state.hub.inbox.is_stopped(fixture.first),
        "only the cancelled member stays stopped"
    );
    assert!(!cloud::start_in_cloud(&mut state, member, cloud::StartCause::Retry).await);
    assert!(!state.cloud.is_moving(member));
    assert!(state.hub.status.failure(member).is_none());
}

/// A new channel `#site` whose agents run in the cloud, in a project at
/// `dir`. Returns its coordinator.
async fn cloud_channel(fixture: &Fixture, dir: &std::path::Path) -> AgentId {
    let (project_id, _) = super::support::open_project(&fixture.hub, dir);
    let in_cloud = NewChannel {
        slug: "site".to_string(),
        title: "Website relaunch".to_string(),
        placement: aura_store_db::ChannelPlacement::Cloud,
        project_id: Some(project_id),
        ..NewChannel::default()
    };
    channels::create_channel(&fixture.hub, in_cloud)
        .await
        .unwrap()
        .coordinator
}

#[tokio::test]
async fn a_member_waiting_for_its_first_work_is_stopped_or_archived_and_never_boots() {
    let (fixture, _commands) = fixture();
    let dir = tempfile::TempDir::new().unwrap();
    let coordinator = cloud_channel(&fixture, dir.path()).await;
    let add = || {
        channels::add_agent(&fixture.hub, coordinator, "reviewer")
            .unwrap()
            .agent_id()
    };
    let (stopped, archived) = (add(), add());
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);

    // Its first work is on its way when the user says to stop.
    assign_footer(&fixture, coordinator, &code(&fixture, stopped)).await;
    let first_work = notices.try_recv().unwrap();
    let said = act(&mut state, coordinator, MemberAction::Stop, stopped).await;
    assert!(said.is_ok(), "{said:?}");
    assert!(!subagents::lock(&state.hub.cloud_starts).contains(&stopped));
    notices::handle_notice(&mut state, first_work).await;
    assert!(
        !state.cloud.is_moving(stopped),
        "no start for work taken back"
    );
    assert!(state.hub.status.failure(stopped).is_none(), "none tried");
    assert!(!state.hub.is_working(stopped));

    assign_footer(&fixture, coordinator, &code(&fixture, archived)).await;
    let _first_work = notices.try_recv().unwrap();
    let said = act(&mut state, coordinator, MemberAction::Archive, archived).await;
    assert_eq!(said, Ok("archived".to_string()));
    assert!(!subagents::lock(&state.hub.cloud_starts).contains(&archived));
    assert_eq!(state.hub.inbox.owed_by(archived), 0);
}

#[tokio::test]
async fn a_member_archived_mid_start_is_archived_and_its_start_runs_nothing() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let token = state.cloud.begin_test_start(&state.hub, member);
    queue_footer(&fixture, &mut state, &mut notices, (coordinator, member)).await;

    let said = act(&mut state, coordinator, MemberAction::Archive, member).await;
    assert_eq!(said, Ok("archived".to_string()));
    assert!(token.is_cancelled());
    assert!(
        subagents::lock(&state.hub.registry)
            .find(member)
            .unwrap()
            .archived
    );
    assert!(!state.hub.status.is_starting(member));
    assert_eq!(state.queued.len(member), 0);
    assert_settles_to_nothing(&mut state, member).await;
}

#[tokio::test]
async fn a_start_that_failed_as_the_stop_came_is_neither_failed_nor_held() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    subagents::lock(&fixture.hub.cloud_members).insert(member);
    state.cloud.begin_test_start(&state.hub, member);
    queue_footer(&fixture, &mut state, &mut notices, (coordinator, member)).await;

    // The placing failed; the loop hasn't heard its move end yet.
    state
        .cloud
        .fail_test_start_as(member, "it does not build", false);
    let said = act(&mut state, coordinator, MemberAction::Stop, member).await;
    assert!(said.is_ok(), "{said:?}");
    assert_cancelled(&state, &mut notices, member);
    assert_settles_to_nothing(&mut state, member).await;
    assert!(notices.try_recv().is_err(), "nobody told it failed");
}

#[tokio::test]
async fn a_start_held_for_a_retry_is_let_go_and_not_tried_again() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    subagents::lock(&fixture.hub.cloud_members).insert(member);
    state.cloud.begin_test_start(&state.hub, member);
    queue_footer(&fixture, &mut state, &mut notices, (coordinator, member)).await;
    state
        .cloud
        .fail_test_start(member, "the machine did not start");
    cloud::handle_ended(&mut state, cloud::Ended::Move(member)).await;
    assert!(state.hub.recovery.is_held(member), "held for a retry");

    let said = act(&mut state, coordinator, MemberAction::Stop, member).await;
    assert!(said.is_ok(), "{said:?}");
    assert!(!state.hub.recovery.is_held(member));
    assert!(
        state.hub.status.failure(member).is_none(),
        "shown as stopped"
    );
    assert_cancelled(&state, &mut notices, member);

    let later = aura_core_types::time::now_ms() + 24 * 60 * 60_000;
    crate::event_loop::recover::tick_at(&mut state, later).await;
    assert!(!state.cloud.is_moving(member), "no retry");
    assert!(state.hub.status.failure(member).is_none(), "none tried");
}

/// What the coordinator asks to take back what `code` hasn't started.
fn take_back_from(code: &str) -> AssignArgs {
    AssignArgs {
        attachments: None,
        to: Some(code.to_string()),
        agent: None,
        subject: String::new(),
        prompt: String::new(),
        todo_id: None,
        withdraw: true,
        fresh: None,
        placement: None,
        delivery: None,
        plan_only: false,
    }
}

/// `assign` with `withdraw` from `coordinator` to `member`, the loop
/// answering what it asks meanwhile. Returns what the tool said.
async fn withdraw(state: &mut LoopState<'_>, coordinator: AgentId, member: &str) -> String {
    let hub = Arc::clone(&state.hub);
    let mut asks = hub.coordinated.members.take_asks().unwrap();
    let serve = async {
        if let Some(ask) = asks.recv().await {
            handle_member_ask(state, ask).await;
        }
    };
    let taken = tokio::select! {
        taken = assign(&hub, coordinator, take_back_from(member)) => taken,
        () = async { serve.await; std::future::pending().await } => unreachable!(),
    };
    taken.unwrap()
}

#[tokio::test]
async fn taking_back_work_of_a_starting_member_with_more_waiting_lets_its_start_go_on() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let name = code(&fixture, member);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);

    // The user wrote to it too: its start goes on for that.
    let token = state.cloud.begin_test_start(&state.hub, member);
    queue_footer(&fixture, &mut state, &mut notices, (coordinator, member)).await;
    handle_ui_event(&mut state, message(member, "and the header", true), &links).await;
    assert_eq!(state.queued.len(member), 2);
    let said = withdraw(&mut state, coordinator, &name).await;
    assert!(said.contains("its start goes on"), "{said}");
    assert!(!token.is_cancelled());
    assert!(state.hub.status.is_starting(member));
}

#[tokio::test]
async fn taking_back_the_only_work_of_a_starting_member_says_its_start_was_cancelled() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let name = code(&fixture, member);
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let token = state.cloud.begin_test_start(&state.hub, member);
    queue_footer(&fixture, &mut state, &mut notices, (coordinator, member)).await;

    let said = withdraw(&mut state, coordinator, &name).await;
    assert!(said.contains("its start was cancelled"), "{said}");
    assert!(token.is_cancelled());
    assert_cancelled(&state, &mut notices, member);
    assert_settles_to_nothing(&mut state, member).await;
}

/// A cloud hub on fake boxd on which `agent` was just placed on
/// [`MACHINE`], as a start finishing does.
pub(super) async fn hub_placing(
    agent: AgentId,
    dir: &std::path::Path,
) -> (Arc<CloudHub>, FakeProvider) {
    placed_fixture(agent, dir, None).await
}

pub(super) async fn placed_fixture(
    agent: AgentId,
    dir: &std::path::Path,
    managed: Option<MachineStatus>,
) -> (Arc<CloudHub>, FakeProvider) {
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(RocksStore::open(dir.join("db"), false).unwrap());
    let fake = FakeProvider::new();
    let hub = if managed.is_some() {
        hooks::managed_work_hub(dir, store, fake.clone()).unwrap()
    } else {
        CloudHub::new(
            aura_config::CloudConfig::defaults(),
            store,
            dir.join("cloud"),
            Arc::new(fake.clone()),
            aura_engine_cloud::snapshots::AuraBinary::Installed,
        )
        .unwrap()
    };
    // The node refuses connections: letting go moves it without a copy.
    fake.on_exec(Arc::new(|_, _, _| ExecOutput {
        exit_code: 7,
        stdout: Vec::new(),
        stderr: b"Connection refused (os error 111)".to_vec(),
    }));
    let mut info = machine();
    if let Some(status) = managed {
        info.status = status;
        hooks::bind_managed_slot(&hub, agent, &mut info);
    }
    fake.insert_machine(info);
    let hex = agent.to_hex();
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    hub.fleet()
        .adopt(&hex, "0://member", "p1", MACHINE, ("", Vec::new()), None)
        .await
        .unwrap();
    hooks::insert_placement(&hub, hex, placement(project));
    (hub, fake)
}

/// [`MACHINE`], running, as boxd lists it.
fn machine() -> MachineInfo {
    MachineInfo {
        id: "m-9".into(),
        name: MACHINE.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 2,
        memory_bytes: 4 << 30,
        disk_bytes: 20 << 30,
        domain: "http://127.0.0.1:9".into(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels: std::collections::BTreeMap::new(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    }
}

/// The placement of an agent on [`MACHINE`], its project at `project_dir`.
fn placement(project_dir: std::path::PathBuf) -> PlacedAgent {
    PlacedAgent {
        zns: "0://member".into(),
        name: "eng".into(),
        code: None,
        project: "p1".into(),
        project_dir,
        machine: MACHINE.into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    }
}

#[tokio::test]
async fn a_start_placed_as_the_stop_came_lets_its_machine_go_and_never_starts() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let cloud_dir = TempDir::new().unwrap();
    let mut state = loop_state(&fixture, &mut b);
    let (hub, fake) = hub_placing(member, cloud_dir.path()).await;
    state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
    let mut ended = state.cloud.take_ended();
    state.cloud.begin_test_start(&state.hub, member);
    queue_footer(&fixture, &mut state, &mut notices, (coordinator, member)).await;

    // The placing finished; the loop hasn't heard its move end yet.
    let said = act(&mut state, coordinator, MemberAction::Stop, member).await;
    assert!(said.is_ok(), "{said:?}");
    assert_cancelled(&state, &mut notices, member);
    cloud::handle_ended(&mut state, cloud::Ended::Move(member)).await;
    assert!(!state.hub.is_working(member), "no first turn on it");
    assert!(state.cloud.is_moving(member), "its machine is being let go");
    assert!(state.cloud.start_holds(member));

    // Archiving it meanwhile leaves the machine to that.
    let archived = act(&mut state, coordinator, MemberAction::Archive, member).await;
    assert_eq!(archived, Ok("archived".to_string()));

    let let_go = tokio::time::timeout(Duration::from_secs(120), ended.recv())
        .await
        .expect("the letting go ends")
        .unwrap();
    cloud::handle_ended(&mut state, let_go).await;
    assert!(!state.cloud.is_moving(member));
    assert!(!state.cloud.start_holds(member));
    assert!(!hub.is_placed(member));
    assert!(fake.machine_names().is_empty(), "{:?}", fake.calls());
    assert!(!state.hub.is_working(member));
}
