//! A cloud hub (`docs/aura-in-the-cloud.md` P6a) runs no agent itself:
//! coordinators and members are placed on machines of their own, and
//! work, local placements and terminals that would run here are refused.

use super::*;
use crate::event_loop::inbox::{assign, AssignArgs};
use crate::hub_mode::{HubMode, RUNS_NO_AGENTS};
use aura_store_db::{ChannelPlacement, NewChannel};
use std::collections::HashSet;

/// A fixture whose hub is a cloud hub, with the cloud check passing.
fn cloud_fixture() -> (Fixture, mpsc::Receiver<UiCommand>) {
    let (fixture, commands) = fixture();
    fixture.hub.set_hub_mode(HubMode::Cloud);
    fixture.hub.inbox.cloud_check.set(|| None);
    (fixture, commands)
}

/// Whether `agent` waits for, and is kept to, a cloud machine.
fn in_cloud_sets(fixture: &Fixture, agent: AgentId) -> (bool, bool) {
    (
        subagents::lock(&fixture.hub.cloud_starts).contains(&agent),
        subagents::lock(&fixture.hub.cloud_members).contains(&agent),
    )
}

/// A new channel `slug` whose members run where `placement` says, in a
/// project at `dir`. Returns its coordinator.
async fn channel(fixture: &Fixture, placement: ChannelPlacement, dir: &std::path::Path) -> AgentId {
    let project_id = Some(super::support::open_project(&fixture.hub, dir).0);
    let new = NewChannel {
        slug: "site".to_string(),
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

/// A new `definition` member for a todo of its own, running where
/// `placement` says.
fn new_member(definition: &str, placement: Option<ChannelPlacement>) -> AssignArgs {
    AssignArgs {
        attachments: None,
        to: None,
        agent: Some(definition.to_string()),
        subject: "Footer".to_string(),
        prompt: "Make the footer links work.".to_string(),
        todo_id: Some(format!("todo-{definition}")),
        withdraw: false,
        fresh: None,
        placement,
        delivery: None,
        plan_only: false,
    }
}

/// Start a new `definition` member in `coordinator`'s channel; returns it.
async fn start(
    fixture: &Fixture,
    coordinator: AgentId,
    definition: &str,
    placement: Option<ChannelPlacement>,
) -> AgentId {
    let before: HashSet<AgentId> = subagents::lock(&fixture.hub.channel_members).clone();
    assign(&fixture.hub, coordinator, new_member(definition, placement))
        .await
        .unwrap();
    let after = subagents::lock(&fixture.hub.channel_members).clone();
    let [member] = after
        .difference(&before)
        .copied()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    member
}

#[tokio::test]
async fn the_mode_is_set_once_and_a_local_hub_claims_nothing() {
    let (fixture, _commands) = fixture();
    assert_eq!(fixture.hub.hub_mode(), HubMode::Local);
    assert!(!fixture.hub.claim_for_cloud(fixture.first));
    assert_eq!(in_cloud_sets(&fixture, fixture.first), (false, false));

    fixture.hub.set_hub_mode(HubMode::Cloud);
    fixture.hub.set_hub_mode(HubMode::Local);
    assert_eq!(
        fixture.hub.hub_mode(),
        HubMode::Cloud,
        "the first mode stays"
    );
}

#[tokio::test]
async fn a_cloud_hub_claims_an_agent_for_a_machine_once() {
    let (fixture, _commands) = cloud_fixture();
    assert!(fixture.hub.claim_for_cloud(fixture.first));
    assert_eq!(in_cloud_sets(&fixture, fixture.first), (true, true));

    // Placed since: a later claim doesn't ask for another start.
    subagents::lock(&fixture.hub.cloud_starts).remove(&fixture.first);
    assert!(fixture.hub.claim_for_cloud(fixture.first));
    assert_eq!(in_cloud_sets(&fixture, fixture.first), (false, true));
}

#[tokio::test]
async fn a_new_channels_coordinator_waits_for_a_machine_before_its_first_turn() {
    let (fixture, _commands) = cloud_fixture();
    let dir = tempfile::TempDir::new().unwrap();
    let coordinator = channel(&fixture, ChannelPlacement::Local, dir.path()).await;
    assert_eq!(in_cloud_sets(&fixture, coordinator), (true, true));
}

#[tokio::test]
async fn every_member_of_a_cloud_hub_runs_on_a_machine_leads_included() {
    let (fixture, _commands) = cloud_fixture();
    let dir = tempfile::TempDir::new().unwrap();
    let coordinator = channel(&fixture, ChannelPlacement::Local, dir.path()).await;

    let member = start(&fixture, coordinator, "reviewer", None).await;
    assert_eq!(in_cloud_sets(&fixture, member), (true, true));
    let lead = start(
        &fixture,
        coordinator,
        crate::agent_definitions::LEAD_DEFINITION,
        None,
    )
    .await;
    assert_eq!(in_cloud_sets(&fixture, lead), (true, true));
}

#[tokio::test]
async fn a_member_chosen_to_run_here_is_refused_on_a_cloud_hub() {
    let (fixture, _commands) = cloud_fixture();
    let dir = tempfile::TempDir::new().unwrap();
    let coordinator = channel(&fixture, ChannelPlacement::Cloud, dir.path()).await;
    let before = subagents::lock(&fixture.hub.channel_members).len();

    let local = new_member("reviewer", Some(ChannelPlacement::Local));
    let refused = assign(&fixture.hub, coordinator, local).await.unwrap_err();
    assert!(refused.to_string().contains(RUNS_NO_AGENTS), "{refused}");
    assert_eq!(subagents::lock(&fixture.hub.channel_members).len(), before);
}

#[tokio::test]
async fn work_given_an_agent_on_a_cloud_hub_never_runs_here() {
    let (fixture, mut commands) = cloud_fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);

    // The fixture has no boxd key: the agent can't be placed, so it waits.
    handle_ui_event(&mut state, message(fixture.first, "hello", true), &links).await;
    assert!(!state.hub.is_working(fixture.first), "nothing runs here");
    assert!(subagents::lock(&fixture.hub.cloud_members).contains(&fixture.first));
    assert!(
        fixture.sent_by(fixture.first).is_empty(),
        "no model call here"
    );

    // Work that reaches the local runner anyway is refused, saying why.
    drain(&mut commands);
    let work = crate::event_loop::turns::Work::Prompt {
        prompt: crate::event_loop::turns::Prompt::typed("hello".to_string(), Vec::new()),
        shown: true,
    };
    crate::event_loop::start_work::start_work(&mut state, fixture.second, work).await;
    assert!(!state.hub.is_working(fixture.second));
    let hex = fixture.second.to_hex();
    assert!(drain(&mut commands).into_iter().any(|(to, command)| {
        to.as_deref() == Some(hex.as_str())
            && matches!(command, UiCommand::ShowError(text) if text == RUNS_NO_AGENTS)
    }));
}

#[tokio::test]
async fn a_cloud_hub_opens_no_terminal_of_its_own() {
    let (fixture, mut commands) = cloud_fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    drain(&mut commands);

    let open = aura_ui::events::TerminalRequest::Open {
        agent_id: fixture.first.to_hex(),
        cols: 80,
        rows: 24,
    };
    handle_ui_event(&mut state, UiEvent::Terminal(open), &links).await;
    assert!(drain(&mut commands)
        .into_iter()
        .any(|(_, command)| matches!(
            command,
            UiCommand::Terminal(aura_ui::events::TerminalUpdate::Unavailable { .. })
        )));
}

#[tokio::test]
async fn slash_local_is_refused_on_a_cloud_hub() {
    let (fixture, mut commands) = cloud_fixture();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    drain(&mut commands);

    let agent = fixture.first.to_hex();
    crate::event_loop::cloud::handle_set_placement(
        &mut state,
        &agent,
        aura_ui::host::PlacementView::Local,
    )
    .await;
    let said = drain(&mut commands);
    assert!(super::helpers::system_texts(&said).contains(RUNS_NO_AGENTS));
}
