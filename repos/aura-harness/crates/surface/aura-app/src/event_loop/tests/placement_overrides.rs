//! A coordinator choosing where one new member runs with `assign`'s
//! `placement`, over its channel's setting: a cloud member of a local
//! channel, a local member of a cloud channel, the default, and what it
//! refuses. A chosen placement holds for the member's later work and
//! across restarts.

use super::inbox::code;
use super::*;
use crate::event_loop::inbox::{assign, AssignArgs};
use crate::event_loop::subagents::assign_tool_definition;
use aura_store_db::{ChannelPlacement, NewChannel};
use std::collections::HashSet;

/// What the cloud check says.
type Check = fn() -> Option<String>;

/// The cloud check, as when a boxd key is set up.
fn cloud_set_up() -> Check {
    || None
}

/// The cloud check, as when no boxd key is set up.
fn no_cloud() -> Check {
    || Some(aura_config::MISSING_CREDENTIAL_NOTICE.to_string())
}

/// A new channel `slug` whose members run where `placement` says, in a
/// project at `dir` when given. Returns its coordinator.
async fn channel(
    fixture: &Fixture,
    slug: &str,
    placement: ChannelPlacement,
    dir: Option<&std::path::Path>,
) -> AgentId {
    let project_id = dir.map(|dir| super::support::open_project(&fixture.hub, dir).0);
    let new = NewChannel {
        slug: slug.to_string(),
        title: "Website relaunch".to_string(),
        placement,
        project_id,
        ..NewChannel::default()
    };
    channels::create_channel(&fixture.hub, new)
        .await
        .unwrap()
        .coordinator
}

/// What the coordinator asks for: a new `reviewer` on the footer, for its
/// todo 5, running where `placement` says.
fn new_reviewer(placement: Option<ChannelPlacement>) -> AssignArgs {
    AssignArgs {
        attachments: None,
        to: None,
        agent: Some("reviewer".to_string()),
        subject: "Footer".to_string(),
        prompt: "Make the footer links work.".to_string(),
        todo_id: Some("5".to_string()),
        withdraw: false,
        fresh: None,
        placement,
        delivery: None,
        plan_only: false,
    }
}

/// Start a new `reviewer` in the channel `coordinator` runs, where
/// `placement` says. Returns it and what the coordinator was told.
async fn start(
    fixture: &Fixture,
    coordinator: AgentId,
    placement: Option<ChannelPlacement>,
) -> (AgentId, String) {
    let before: HashSet<AgentId> = subagents::lock(&fixture.hub.channel_members).clone();
    let said = assign(&fixture.hub, coordinator, new_reviewer(placement))
        .await
        .unwrap();
    let after = subagents::lock(&fixture.hub.channel_members).clone();
    let [member] = after
        .difference(&before)
        .copied()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    (member, said)
}

/// The placement `member`'s row in its channel keeps.
fn row_placement(fixture: &Fixture, member: AgentId) -> Option<ChannelPlacement> {
    let store = fixture.hub.channels.as_ref().unwrap();
    let channel = store.channel_of(&member).unwrap().unwrap();
    let members = store.members(&channel).unwrap();
    members
        .into_iter()
        .find(|row| row.agent_id == member)
        .unwrap()
        .placement
}

/// Whether the hub has `member` waiting for, and kept to, a cloud machine.
fn in_cloud_sets(fixture: &Fixture, member: AgentId) -> (bool, bool) {
    (
        subagents::lock(&fixture.hub.cloud_starts).contains(&member),
        subagents::lock(&fixture.hub.cloud_members).contains(&member),
    )
}

/// Whether `member` runs in the cloud as the hub reads it at a restart.
fn cloud_after_restart(fixture: &Fixture, member: AgentId) -> bool {
    let sets = channels::load_channels(
        fixture.hub.channels.as_ref(),
        &mut subagents::lock(&fixture.hub.registry),
    );
    sets.cloud.contains(&member)
}

/// Give `member` a fix of its work on a fresh conversation, as `to` does.
async fn send_fix(fixture: &Fixture, coordinator: AgentId, member: AgentId) {
    let fix = AssignArgs {
        to: Some(code(fixture, member)),
        agent: None,
        todo_id: None,
        fresh: Some(true),
        ..new_reviewer(None)
    };
    assign(&fixture.hub, coordinator, fix).await.unwrap();
}

#[tokio::test]
async fn a_coordinator_starts_a_cloud_member_in_a_local_channel_and_it_stays_there() {
    let (fixture, _commands) = fixture();
    fixture.hub.inbox.cloud_check.set(cloud_set_up());
    let dir = tempfile::TempDir::new().unwrap();
    let coordinator = channel(&fixture, "docs", ChannelPlacement::Local, Some(dir.path())).await;

    let (member, said) = start(&fixture, coordinator, Some(ChannelPlacement::Cloud)).await;

    assert!(said.contains("(new member)"), "{said}");
    assert!(said.contains("Cloud placement requested"), "{said}");
    assert!(said.contains("Startup is unconfirmed"), "{said}");
    assert!(!said.contains("runs on a cloud machine"), "{said}");
    assert_eq!(in_cloud_sets(&fixture, member), (true, true));
    assert_eq!(
        row_placement(&fixture, member),
        Some(ChannelPlacement::Cloud)
    );
    assert!(
        cloud_after_restart(&fixture, member),
        "kept across a restart"
    );

    // A fix sent with `to`, fresh, goes where it runs: nowhere new.
    subagents::lock(&fixture.hub.cloud_starts).clear();
    send_fix(&fixture, coordinator, member).await;
    assert_eq!(in_cloud_sets(&fixture, member), (false, true));
}

async fn status(state: &mut LoopState<'_>, member: AgentId) -> serde_json::Value {
    use crate::event_loop::coordinator_view::machines::desk::MachineAsk;
    let (reply, answer) = tokio::sync::oneshot::channel();
    cloud::handle_machine_ask(state, MachineAsk::Status { member, reply }).await;
    answer.await.unwrap().unwrap()
}

#[tokio::test]
async fn cloud_status_distinguishes_the_coordinator_from_a_member_awaiting_a_machine() {
    let (fixture, _commands) = fixture();
    fixture.hub.inbox.cloud_check.set(cloud_set_up());
    let dir = TempDir::new().unwrap();
    let coordinator = channel(&fixture, "docs", ChannelPlacement::Local, Some(dir.path())).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    assert_eq!(status(&mut state, coordinator).await["state"], "unplaced");

    let hub = super::startup_cloud::cloud(&fixture, &dir);
    cloud::finish_connection(&mut state, Some(hub), false).await;
    let own = status(&mut state, coordinator).await;
    assert_eq!(own["state"], "unplaced");
    assert_eq!(own["placed"], false);
    assert!(own["machine"].is_null());
    assert!(own["reachable"].is_null());

    let (member, _) = start(&fixture, coordinator, Some(ChannelPlacement::Cloud)).await;
    let queued = status(&mut state, member).await;
    assert_eq!(queued["state"], "queued");
    assert_eq!(queued["placed"], false);
    assert_eq!(queued["claim_cached"], false);
    assert!(queued.get("unsaved").is_none());
    state.cloud.begin_test_start(&state.hub, member);
    subagents::lock(&state.hub.cloud_starts).remove(&member);
    let starting = status(&mut state, member).await;
    assert_eq!(starting["state"], "starting");
    assert_eq!(starting["starting"], true);
    assert_eq!(starting["placed"], false);
}

#[tokio::test]
async fn manual_start_hold_reaches_the_assigner_without_settling_the_report() {
    use crate::event_loop::coordinator_view::troubles;
    let (fixture, _commands) = fixture();
    fixture.hub.inbox.cloud_check.set(cloud_set_up());
    let dir = TempDir::new().unwrap();
    let coordinator = channel(&fixture, "docs", ChannelPlacement::Local, Some(dir.path())).await;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    let (member, _) = start(&fixture, coordinator, Some(ChannelPlacement::Cloud)).await;
    state.cloud.begin_test_start(&state.hub, member);
    subagents::lock(&state.hub.cloud_starts).remove(&member);
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    state.cloud.fail_test_placement(
        member,
        aura_engine_cloud::CloudError::FreshSignInRequired("grant expired".into()),
    );
    cloud::handle_ended(&mut state, cloud::Ended::Move(member)).await;

    let held = status(&mut state, member).await;
    assert_eq!(held["state"], "held");
    assert_eq!(held["manual_retry"], true);
    assert_eq!(held["starting"], false);
    assert_eq!(held["placed"], false);
    assert!(held["failure"].as_str().unwrap().contains("Retry"));

    let due = std::time::Instant::now() + troubles::GATHER;
    troubles::flush_at(&state, due).await;
    let hold = notices.try_recv().unwrap();
    assert_eq!(hold.to, coordinator);
    assert!(hold.inbox.is_none());
    assert!(hold.prompt.contains(&code(&fixture, member)));
    assert!(hold.prompt.contains("still queued"));
    assert!(hold.prompt.contains("cloud_status"));
    assert!(notices.try_recv().is_err());
    assert_eq!(state.queued.len(member), 1);
    assert_eq!(state.hub.inbox.owed_by(member), 1);
    assert!(state.hub.inbox.is_parked(member));
}

#[tokio::test]
async fn a_cloud_member_of_a_local_channel_never_falls_back_to_working_here() {
    let (fixture, _commands) = fixture();
    fixture.hub.inbox.cloud_check.set(cloud_set_up());
    let dir = tempfile::TempDir::new().unwrap();
    let coordinator = channel(&fixture, "docs", ChannelPlacement::Local, Some(dir.path())).await;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);

    let (member, _) = start(&fixture, coordinator, Some(ChannelPlacement::Cloud)).await;
    // The fixture has no boxd key: its machine can't be had.
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;

    assert!(!state.hub.is_working(member), "nothing runs here instead");
    let report = notices.try_recv().unwrap();
    assert_eq!(report.to, coordinator);
    assert!(
        report.prompt.contains("Could not start on a cloud machine")
            && report.prompt.contains("This member runs only in the cloud"),
        "{}",
        report.prompt
    );
}

#[tokio::test]
async fn a_coordinator_starts_a_local_member_in_a_cloud_channel_and_it_works_here() {
    let (fixture, _commands) = fixture();
    // The cloud is never asked about for a local member.
    fixture.hub.inbox.cloud_check.set(no_cloud());
    let dir = tempfile::TempDir::new().unwrap();
    let coordinator = channel(&fixture, "site", ChannelPlacement::Cloud, Some(dir.path())).await;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    let (member, said) = start(&fixture, coordinator, Some(ChannelPlacement::Local)).await;

    assert!(said.contains("runs on this computer"), "{said}");
    assert_eq!(in_cloud_sets(&fixture, member), (false, false));
    assert_eq!(
        row_placement(&fixture, member),
        Some(ChannelPlacement::Local)
    );
    assert!(
        !cloud_after_restart(&fixture, member),
        "kept across a restart"
    );

    // A fix sent with `to`, fresh, keeps it here.
    send_fix(&fixture, coordinator, member).await;
    assert_eq!(in_cloud_sets(&fixture, member), (false, false));

    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert!(
        state.hub.is_working(member),
        "its work runs on this computer"
    );
    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, member);
    handle_work_done(&mut state, finished).await;
}

#[tokio::test]
async fn without_a_placement_a_new_member_follows_its_channel() {
    let (fixture, _commands) = fixture();
    let dir = tempfile::TempDir::new().unwrap();
    let in_cloud = channel(&fixture, "site", ChannelPlacement::Cloud, Some(dir.path())).await;
    let here = channel(&fixture, "docs", ChannelPlacement::Local, None).await;

    let (cloud_member, said) = start(&fixture, in_cloud, None).await;
    assert!(said.contains("Startup is unconfirmed"), "{said}");
    assert!(!said.contains("channel's default"), "{said}");
    assert_eq!(in_cloud_sets(&fixture, cloud_member), (true, true));
    assert_eq!(row_placement(&fixture, cloud_member), None);
    assert!(cloud_after_restart(&fixture, cloud_member));

    let (local_member, said) = start(&fixture, here, None).await;
    assert!(!said.contains("channel's default"), "{said}");
    assert_eq!(in_cloud_sets(&fixture, local_member), (false, false));
    assert_eq!(row_placement(&fixture, local_member), None);
    assert!(!cloud_after_restart(&fixture, local_member));
}

#[tokio::test]
async fn a_placement_that_cannot_be_had_is_refused_and_starts_nobody() {
    let (fixture, _commands) = fixture();
    let dir = tempfile::TempDir::new().unwrap();
    let with_project = channel(&fixture, "docs", ChannelPlacement::Local, Some(dir.path())).await;
    let without_project = channel(&fixture, "notes", ChannelPlacement::Local, None).await;
    let (member, _) = start(&fixture, with_project, None).await;
    let moving = AssignArgs {
        to: Some(code(&fixture, member)),
        agent: None,
        ..new_reviewer(Some(ChannelPlacement::Cloud))
    };
    let cloud = || new_reviewer(Some(ChannelPlacement::Cloud));
    let cases = [
        (
            no_cloud(),
            with_project,
            cloud(),
            "can't start a member on a cloud machine: Cloud needs BOXD_API_KEY",
        ),
        (
            cloud_set_up(),
            without_project,
            cloud(),
            "#notes has no project",
        ),
        (
            cloud_set_up(),
            with_project,
            moving,
            "`placement` only sets where a new member runs",
        ),
    ];
    for (check, coordinator, args, expected) in cases {
        fixture.hub.inbox.cloud_check.set(check);
        let before = subagents::lock(&fixture.hub.registry).agents().len();
        let error = assign(&fixture.hub, coordinator, args).await.unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
        assert_eq!(
            subagents::lock(&fixture.hub.registry).agents().len(),
            before
        );
    }
    assert!(subagents::lock(&fixture.hub.cloud_starts).is_empty());
}

#[tokio::test]
async fn the_assign_tool_offers_the_placement_and_says_when_to_use_it() {
    let (fixture, _commands) = fixture();
    let definitions = subagents::lock(&fixture.hub.definitions);
    let assign = assign_tool_definition(&definitions).unwrap();
    let placement = &assign.input_schema["properties"]["placement"];
    assert_eq!(
        placement["enum"],
        serde_json::json!(["local", "cloud", null])
    );
    assert!(assign
        .description
        .contains("cloud-only channel, never use `local`"));
    assert!(
        !assign.input_schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field == "placement"),
        "leaving it out follows the channel"
    );
    assert!(
        assign.description.contains("set `placement`"),
        "{}",
        assign.description
    );
    assert!(assign
        .description
        .contains("`cloud` for heavy or long work"));
    assert!(assign
        .description
        .contains("`local` for work that needs this computer"));
}
