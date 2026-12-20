//! `/plan` in a channel's chat. With a request it goes to the coordinator
//! (its review is `plan_review.rs`'s); bare, a new member of the channel
//! plans, in plan mode, in a chat of its own the session puts on screen,
//! then builds and ships the plan without being asked. The coordinator
//! never enters plan mode.

use super::*;
use crate::event_loop::factory::flow::Stage;
use crate::event_loop::factory::hooks::SHIP_PROMPT;
use aura_context_prompts::system::sections::plan_mode::{render, Build};
use aura_ui::events::ChannelCommand;
use aura_ui::events::{ChannelSummary, MessageRole};
use aura_ui::host::PlacementView;

/// Channel `#site`, made and opened through the UI, whose agents run at
/// `placement`. Returns its coordinator, which is on screen.
async fn open_site(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    placement: PlacementView,
) -> AgentId {
    let create = UiEvent::CreateChannel {
        slug: "site".to_string(),
        title: "Website relaunch".to_string(),
        description: String::new(),
        project_id: None,
        placement,
        working_folder: None,
        target_branch: None,
        repo: aura_ui::events::ChannelRepoSetup::None,
    };
    handle_ui_event(state, create, links).await;
    let channel = (fixture.hub.channels.as_ref().unwrap().by_slug("site"))
        .unwrap()
        .unwrap();
    assert_eq!(state.active, channel.coordinator);
    channel.coordinator
}

fn plan_in(coordinator: AgentId, text: &str) -> UiEvent {
    UiEvent::PlanInChannel {
        agent_id: coordinator.to_hex(),
        text: text.to_string(),
        attachments: Vec::new(),
    }
}

/// The planner `/plan` started: the agent on screen, a new member of the
/// channel, in plan mode while the coordinator is not.
fn planner_on_screen(fixture: &Fixture, state: &LoopState<'_>, coordinator: AgentId) -> AgentId {
    let planner = state.active;
    assert_ne!(planner, coordinator);
    let member = lock_registry_agent(fixture, planner);
    assert_eq!(
        member.definition.as_deref(),
        Some(channels::PLANNER_DEFINITION)
    );
    assert!(subagents::lock(&state.hub.channel_members).contains(&planner));
    assert_eq!(state.hub.mode_of(planner), PermissionMode::Plan);
    assert_eq!(state.hub.mode_of(coordinator), PermissionMode::Agent);
    planner
}

fn lists_member(channels: &[ChannelSummary], hex: &str) -> bool {
    channels
        .iter()
        .any(|channel| channel.members.iter().any(|member| member.id == hex))
}

/// The lines `sent` shows in `agent`'s chat from the harness.
fn notes_to(sent: &[(Option<String>, UiCommand)], agent: AgentId) -> Vec<String> {
    let hex = agent.to_hex();
    sent.iter()
        .filter(|(to, _)| to.as_deref() == Some(hex.as_str()))
        .filter_map(|(_, command)| match command {
            UiCommand::ShowMessage(message) if message.role == MessageRole::System => {
                Some(message.content.clone())
            }
            _ => None,
        })
        .collect()
}

/// Whether `notes` ask the user to get the build started.
fn ask_to_build(notes: &[String]) -> bool {
    notes.iter().any(|note| note.contains("\"implement\""))
}

/// Finish the turn `agent` runs.
async fn finish(state: &mut LoopState<'_>, done: &mut mpsc::Receiver<WorkDone>, agent: AgentId) {
    let finished = next_done(done).await;
    assert_eq!(finished.agent_id, agent);
    handle_work_done(state, finished).await;
}

/// A planner started with `text` as its request, as `/plan` used to and as
/// [`channels::start_planner`] still can.
async fn planner_asked(state: &mut LoopState<'_>, coordinator: AgentId, text: &str) {
    channels::start_planner(state, coordinator, text.to_string(), Vec::new()).await;
}

#[tokio::test]
async fn plan_with_a_request_goes_to_the_coordinator_and_starts_no_planner() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = open_site(&fixture, &mut state, &links, PlacementView::Local).await;
    let _ = drain(&mut commands);

    handle_ui_event(
        &mut state,
        plan_in(coordinator, "Design the login flow"),
        &links,
    )
    .await;
    assert_eq!(state.active, coordinator, "no planner comes on screen");
    let channel = (fixture.hub.channels.as_ref().unwrap().by_slug("site"))
        .unwrap()
        .unwrap();
    let members = fixture
        .hub
        .channels
        .as_ref()
        .unwrap()
        .members(&channel.id)
        .unwrap();
    assert!(
        members.iter().all(|m| m.agent_id == coordinator),
        "no member was added: {members:?}"
    );
    finish(&mut state, &mut done, coordinator).await;
    let asked = "/plan Design the login flow";
    let texts = user_texts(&state, coordinator);
    assert!(texts.iter().any(|text| text.contains(asked)), "{texts:?}");
    let sent = drain(&mut commands);
    let shown = sent.iter().any(|(to, command)| {
        to.as_deref() == Some(coordinator.to_hex().as_str())
            && matches!(command, UiCommand::TurnStarted { prompt: Some(text) } if text.text == asked)
    });
    assert!(shown, "the coordinator's chat shows the request");
    assert_eq!(state.hub.mode_of(coordinator), PermissionMode::Agent);
}

#[tokio::test]
async fn a_planner_asked_for_a_plan_plans_in_its_own_chat() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = open_site(&fixture, &mut state, &links, PlacementView::Local).await;
    let _ = drain(&mut commands);

    let asked = "Design the login flow";
    planner_asked(&mut state, coordinator, asked).await;
    let planner = planner_on_screen(&fixture, &state, coordinator);
    finish(&mut state, &mut done, planner).await;

    assert_eq!(user_texts(&state, planner), [asked]);
    assert!(
        fixture.sent_by(coordinator).is_empty(),
        "no coordinator turn"
    );
    assert_eq!(
        state.hub.factory_flows.stage(planner),
        Some(Stage::Planning)
    );
    let sent = drain(&mut commands);
    let notes = notes_to(&sent, planner);
    assert!(!ask_to_build(&notes), "{notes:?}");
    let hex = planner.to_hex();
    let listed = sent.iter().position(|(_, command)| {
        matches!(command, UiCommand::SetChannels(channels) if lists_member(channels, &hex))
    });
    let shown = sent
        .iter()
        .position(|(_, command)| matches!(command, UiCommand::SetActiveAgent(id) if *id == hex));
    assert!(
        listed.expect("the planner listed") < shown.expect("the planner shown"),
        "the UI keeps the channel open only for its members"
    );
}

#[tokio::test]
async fn a_bare_plan_leaves_the_planner_waiting_in_plan_mode() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = open_site(&fixture, &mut state, &links, PlacementView::Local).await;
    let _ = drain(&mut commands);

    handle_ui_event(&mut state, plan_in(coordinator, " "), &links).await;
    let planner = planner_on_screen(&fixture, &state, coordinator);

    assert!(!state.hub.is_running(planner));
    assert!(state.idle.contains_key(&planner));
    assert!(user_texts(&state, planner).is_empty());
    assert_eq!(
        state.hub.factory_flows.stage(planner),
        Some(Stage::Assigned)
    );
    assert!(site_posts(&fixture).is_empty(), "no request, no plan post");
    let hex = planner.to_hex();
    let sent = drain(&mut commands);
    let told_plan = sent.iter().any(|(to, command)| {
        to.as_deref() == Some(hex.as_str())
            && matches!(command, UiCommand::SetMode(PermissionMode::Plan))
    });
    assert!(told_plan, "the planner's chat shows plan mode");
    let notes = notes_to(&sent, planner);
    assert_eq!(notes, [channels::PLANNER_WAITS]);
}

#[tokio::test]
async fn a_planner_builds_and_ships_the_plan_it_writes_without_being_asked() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = open_site(&fixture, &mut state, &links, PlacementView::Local).await;

    // A bare `/plan`, then the request in the planner's chat. At `yolo`,
    // writing the plan and building it don't ask either.
    handle_ui_event(&mut state, plan_in(coordinator, ""), &links).await;
    let planner = planner_on_screen(&fixture, &state, coordinator);
    unrestricted(&mut state, &links, planner).await;
    let _ = drain(&mut commands);
    let asked = message(planner, "Add a login form; write a plan first", true);
    handle_ui_event(&mut state, asked, &links).await;
    finish(&mut state, &mut done, planner).await;

    // The model was told its plan is built right after its turn, and the
    // chat says the build is next, with nobody asked to start it.
    let planning = (fixture.sent_by(planner).into_iter())
        .find(|sent| sent.system.contains("<plan_mode>"))
        .expect("a model call in plan mode");
    assert!(planning.system.contains(&render(Build::RightAway, true)));
    let notes = notes_to(&drain(&mut commands), planner);
    let ready = (notes.iter())
        .find(|note| note.starts_with("Plan ready: Login form"))
        .unwrap_or_else(|| panic!("no plan-ready note in {notes:?}"));
    assert!(
        ready.ends_with("It is built next, without waiting for approval."),
        "{ready}"
    );
    assert!(!ask_to_build(&notes), "{notes:?}");
    assert!(notes.iter().any(|note| note == "Building Login form"));

    // The build runs out of plan mode, then the agent is asked to ship.
    assert_eq!(
        state.hub.factory_flows.stage(planner),
        Some(Stage::Building)
    );
    assert_eq!(state.hub.mode_of(planner), PermissionMode::Agent);
    finish(&mut state, &mut done, planner).await;
    assert_eq!(
        state.hub.factory_flows.stage(planner),
        Some(Stage::Shipping)
    );
    finish(&mut state, &mut done, planner).await;
    assert_eq!(state.hub.factory_flows.stage(planner), None);
    let texts = user_texts(&state, planner);
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Implement the plan in")),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains(SHIP_PROMPT)),
        "{texts:?}"
    );
}

#[tokio::test]
async fn switching_a_coordinator_to_plan_mode_starts_a_planner_instead() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = open_site(&fixture, &mut state, &links, PlacementView::Local).await;
    let _ = drain(&mut commands);

    let toggle = UiEvent::TogglePlan(coordinator.to_hex());
    handle_ui_event(&mut state, toggle, &links).await;
    let first = planner_on_screen(&fixture, &state, coordinator);
    let set_plan = UiEvent::SetMode {
        agent_id: coordinator.to_hex(),
        mode: PermissionMode::Plan,
    };
    handle_ui_event(&mut state, set_plan, &links).await;
    let second = planner_on_screen(&fixture, &state, coordinator);

    assert_ne!(first, second);
    assert!(!state.hub.is_running(first) && !state.hub.is_running(second));
}

#[tokio::test]
async fn a_planner_in_a_cloud_channel_plans_here_and_says_why() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = open_site(&fixture, &mut state, &links, PlacementView::Cloud).await;
    let _ = drain(&mut commands);

    planner_asked(&mut state, coordinator, "Design the login flow").await;
    let planner = planner_on_screen(&fixture, &state, coordinator);
    assert!(subagents::lock(&state.hub.cloud_starts).is_empty());
    finish(&mut state, &mut done, planner).await;

    assert!(!state.cloud.is_cloud(planner) && !state.cloud.is_moving(planner));
    let notes = notes_to(&drain(&mut commands), planner);
    assert!(
        notes.iter().any(|note| note == channels::PLANS_HERE),
        "{notes:?}"
    );
}

/// Every post of `#site`.
fn site_posts(fixture: &Fixture) -> Vec<aura_store_db::ChannelPost> {
    let store = fixture.hub.channels.as_ref().unwrap();
    let channel = store.by_slug("site").unwrap().unwrap();
    store.posts(&channel.id, None).unwrap()
}

#[tokio::test]
async fn a_plan_request_is_kept_for_history_but_left_out_of_the_digest() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let coordinator = open_site(&fixture, &mut state, &links, PlacementView::Local).await;
    let _ = drain(&mut commands);

    let asked = "Design the login flow";
    planner_asked(&mut state, coordinator, asked).await;
    let planner = planner_on_screen(&fixture, &state, coordinator);

    let posts = site_posts(&fixture);
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert_eq!(posts[0].author, aura_store_db::PostAuthor::User);
    assert_eq!(posts[0].text, asked);
    assert_eq!(posts[0].planner, Some(planner));
    assert_eq!(posts[0].mentions, [planner]);
    let hex = planner.to_hex();
    let sent = drain(&mut commands).into_iter().any(|(to, command)| {
        to == Some(coordinator.to_hex())
            && matches!(command, UiCommand::Channel(ChannelCommand::Post { post, .. })
                if post.planner.as_deref() == Some(hex.as_str()) && post.text == asked)
    });
    assert!(sent, "the coordinator's UI gets it, naming its planner");
    assert_eq!(
        channels::take_digest(&state.hub, coordinator).await,
        None,
        "the coordinator's turns never read it"
    );
}
