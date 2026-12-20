//! The agent-facing picker works on the caller without taking focus from
//! the user, locally through its kernel tool and on a cloud machine
//! through the hub.

use super::*;
use crate::cloud::hub::test_support as hooks;
use crate::cloud::hub::{HubIntegrations, PlacedAgent};
use crate::cloud::CloudHub;
use crate::event_loop::channels::surface::ChannelHubTools;
use crate::event_loop::inbox::HubLink;
use crate::event_loop::model_tools::{self, ModelPickerTool, ModelToolKind, PickerAction};
use aura_core_auth::ProviderKind;
use aura_exec_tools::{Sandbox, Tool, ToolConfig, ToolContext};
use std::future::Future;

const CLAUDE: &str = "claude/claude-sonnet-4-6";
const OPUS: &str = "claude/claude-opus-4-7";
const ASTRA: &str = "chatgpt/gpt-6.3-astra";

fn sign_in(state: &mut LoopState<'_>) {
    state.models = ModelSelection::signed_in(
        state.agent_loop.config(),
        CLAUDE,
        aura_auth::AuthSummary {
            subscriptions: vec![ProviderKind::Claude],
            ..Default::default()
        },
    );
}

/// Run `call` while the loop answers the one picker ask it sends.
async fn served<T>(hub: &AgentHub, state: &mut LoopState<'_>, call: impl Future<Output = T>) -> T {
    let (sender, mut asks) = mpsc::unbounded_channel();
    *crate::event_loop::subagents::lock(&hub.loop_work.picker) = Some(sender);
    let (answer, ()) = tokio::join!(call, async {
        asks.recv().await.unwrap().handle(state).await;
    });
    answer
}

fn select(id: &str) -> PickerAction {
    PickerAction::Select(id.into())
}

fn option<'a>(list: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    list["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("{id} not listed: {list}"))
}

#[tokio::test]
async fn listing_reflects_the_callers_inherited_choice_and_plan_availability() {
    let (f, _commands) = fixture();
    let coordinator = inbox::channel_with_member(&f).await;
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state
        .model_picker(coordinator, &select(OPUS))
        .await
        .unwrap();

    let list = state
        .model_picker(f.second, &PickerAction::List)
        .await
        .unwrap();
    assert_eq!(list["current"], OPUS);
    assert_eq!(list["turn_model"], OPUS);
    assert_eq!(list["scope"], "inherited channel coordinator selection");
    assert_eq!(option(&list, OPUS)["available"], true);
    assert_eq!(option(&list, ASTRA)["available"], false);
    assert_eq!(state.models.pick(f.second), None, "listing must not pin");
    assert_eq!(state.models.current(), CLAUDE);
}

#[tokio::test]
async fn the_kernel_tool_changes_the_callers_chat_not_the_focused_one() {
    let (f, _commands) = fixture();
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state.models.select_for(f.first, OPUS).unwrap();

    let link = HubLink::default();
    link.set(&f.hub);
    let tool = ModelPickerTool::new(link, ModelToolKind::Select);
    let dir = tempfile::TempDir::new().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(f.second);
    let args = serde_json::json!({"id": CLAUDE});
    let result = served(&f.hub, &mut state, tool.execute(&ctx, args)).await;
    let result = result.unwrap();
    assert!(result.ok, "{result:?}");

    assert_eq!(state.active, f.first);
    assert_eq!(state.model_choice(f.second).as_deref(), Some(CLAUDE));
    assert_eq!(state.model_choice(f.first).as_deref(), Some(OPUS));
    let UiCommand::SetModels { current, .. } = state.models.ui_command() else {
        panic!("expected the focused picker's models");
    };
    assert_eq!(current, OPUS);
}

fn published_model(commands: &mut mpsc::Receiver<UiCommand>) -> String {
    drain(commands)
        .into_iter()
        .rev()
        .find_map(|(_, command)| match command {
            UiCommand::SetModels { current, .. } => Some(current),
            _ => None,
        })
        .expect("navigation published the picker")
}

#[tokio::test]
async fn navigation_publishes_the_receivers_next_model() {
    let (f, mut commands) = fixture();
    let coordinator = inbox::channel_with_member(&f).await;
    let channels = f.hub.channels.as_ref().unwrap();
    let channel = channels.channel_of(&f.second).unwrap().unwrap();
    let mut b = borrowed(&f);
    let links = b.links.clone();
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state
        .model_picker(coordinator, &select(OPUS))
        .await
        .unwrap();
    state.model_picker(f.second, &select(CLAUDE)).await.unwrap();

    let mut check = |state: &LoopState<'_>, agent, expected: &str| {
        let current = published_model(&mut commands);
        assert_eq!(state.active, agent);
        assert_eq!(current, expected);
        assert_eq!(current, state.dispatch_models(agent).turn_model());
    };
    for (event, agent, expected) in [
        (UiEvent::OpenChannel(channel.clone()), coordinator, OPUS),
        (UiEvent::OpenChannel(channel.clone()), coordinator, OPUS),
        (UiEvent::SelectAgent(f.second.to_hex()), f.second, CLAUDE),
        (UiEvent::FocusAgent(f.second.to_hex()), f.second, CLAUDE),
        (UiEvent::OpenChannel(channel.clone()), coordinator, OPUS),
        (UiEvent::SelectAgent(f.second.to_hex()), f.second, CLAUDE),
    ] {
        handle_ui_event(&mut state, event, &links).await;
        check(&state, agent, expected);
    }

    state
        .model_picker(f.second, &PickerAction::FollowDefault)
        .await
        .unwrap();
    handle_ui_event(&mut state, UiEvent::SelectAgent(f.first.to_hex()), &links).await;
    check(&state, f.first, CLAUDE);
    handle_ui_event(&mut state, UiEvent::FocusAgent(f.second.to_hex()), &links).await;
    check(&state, f.second, OPUS);
    state
        .model_picker(coordinator, &PickerAction::FollowDefault)
        .await
        .unwrap();
    handle_ui_event(&mut state, UiEvent::OpenChannel(channel), &links).await;
    check(&state, coordinator, CLAUDE);
    handle_ui_event(&mut state, UiEvent::SelectAgent(f.second.to_hex()), &links).await;
    check(&state, f.second, CLAUDE);
}

#[tokio::test]
async fn rejected_choices_preserve_the_callers_previous_pick() {
    let (f, _commands) = fixture();
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state.model_picker(f.second, &select(OPUS)).await.unwrap();

    for id in [ASTRA, "claude/not-a-listed-model", "opus"] {
        state.model_picker(f.second, &select(id)).await.unwrap_err();
        assert_eq!(state.model_choice(f.second).as_deref(), Some(OPUS));
        assert_eq!(state.models.current(), CLAUDE);
    }
}

#[tokio::test]
async fn following_the_default_drops_only_the_callers_own_pick() {
    let (f, _commands) = fixture();
    let coordinator = inbox::channel_with_member(&f).await;
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state
        .model_picker(coordinator, &select(OPUS))
        .await
        .unwrap();
    state.model_picker(f.second, &select(CLAUDE)).await.unwrap();

    let list = state
        .model_picker(f.second, &PickerAction::FollowDefault)
        .await
        .unwrap();
    assert_eq!(state.models.pick(f.second), None);
    assert_eq!(list["current"], OPUS);
    assert_eq!(list["scope"], "inherited channel coordinator selection");
    assert_eq!(state.models.pick(coordinator), Some(OPUS));

    let list = state
        .model_picker(coordinator, &PickerAction::FollowDefault)
        .await
        .unwrap();
    assert_eq!(list["scope"], "application default");
    assert_eq!(state.model_choice(f.second), None);
}

#[tokio::test]
async fn without_a_running_loop_the_picker_says_so() {
    let (f, _commands) = fixture();
    let ask = model_tools::ask(&f.hub, f.second, PickerAction::List).await;
    assert!(ask.unwrap_err().contains("isn't running"));

    let (sender, asks) = mpsc::unbounded_channel();
    *crate::event_loop::subagents::lock(&f.hub.loop_work.picker) = Some(sender);
    drop(asks);
    let ask = model_tools::ask(&f.hub, f.second, PickerAction::List).await;
    assert!(ask.unwrap_err().contains("stopped"));
}

/// A cloud hub with `agent` placed on a machine.
pub(super) fn placed(agent: AgentId, dir: &std::path::Path) -> Arc<CloudHub> {
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(RocksStore::open(dir.join("db"), false).unwrap());
    let hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        store,
        dir.join("cloud"),
        Arc::new(aura_engine_cloud::FakeProvider::new()),
        aura_engine_cloud::snapshots::AuraBinary::Installed,
    )
    .unwrap();
    let placement = PlacedAgent {
        zns: "0://member".into(),
        name: "eng".into(),
        code: None,
        project: "p1".into(),
        project_dir: dir.join("project"),
        machine: "aura-eng7-7e1a".into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    };
    hooks::insert_placement(&hub, agent.to_hex(), placement);
    hub
}

#[tokio::test]
async fn a_cloud_agent_picks_through_its_hub_and_never_a_local_model() {
    let (f, _commands) = fixture();
    let dir = tempfile::TempDir::new().unwrap();
    let cloud = placed(f.second, dir.path());
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state.models = state.models.clone().with_local_installed();
    state.cloud = cloud::CloudState::with_hub(Arc::clone(&cloud));
    let tools = ChannelHubTools::new(&f.hub, Arc::downgrade(&cloud));

    let offered: Vec<String> = tools
        .tools_for(&f.second.to_hex())
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert!(
        offered.iter().any(|name| name == "list_models"),
        "{offered:?}"
    );
    assert!(
        offered.iter().any(|name| name == "select_model"),
        "{offered:?}"
    );
    assert!(tools.tools_for(&f.first.to_hex()).is_empty(), "not placed");

    let local = aura_model::model_catalog::default_local_model_id();
    let here = state
        .model_picker(f.first, &PickerAction::List)
        .await
        .unwrap();
    assert_eq!(option(&here, &local)["available"], true, "{here}");

    let hex = f.second.to_hex();
    let call = tools.call(&hex, "list_models", serde_json::json!({}));
    let list = served(&f.hub, &mut state, call).await.unwrap();
    assert_eq!(option(&list, &local)["available"], false, "{list}");

    let call = tools.call(&hex, "select_model", serde_json::json!({"id": local}));
    served(&f.hub, &mut state, call).await.unwrap_err();
    assert_eq!(state.models.pick(f.second), None);

    let call = tools.call(&hex, "select_model", serde_json::json!({"id": OPUS}));
    let list = served(&f.hub, &mut state, call).await.unwrap();
    assert_eq!(list["current"], OPUS);
    assert_eq!(state.model_choice(f.second).as_deref(), Some(OPUS));
    let ask = cloud::submit::model::request(&state, f.second, &[ProviderKind::Claude]).unwrap();
    assert_eq!(
        ask.model.as_deref(),
        Some(OPUS),
        "the next cloud turn runs it"
    );
}
