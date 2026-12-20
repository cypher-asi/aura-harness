//! An agent moves itself into plan mode and out of it
//! (`enter_plan_mode`, `exit_plan_mode`): no member stays in plan mode,
//! unable to commit or ship, with nobody able to change it.

use super::inbox::channel_with_member;
use super::*;
use crate::event_loop::factory::flow::Stage;
use crate::event_loop::mode_tools::{self, ModeTool, ModeToolKind};
use crate::event_loop::modes::self_switch;
use crate::event_loop::subagents::lock;
use aura_core_types::{ToolProposal, ToolResult};
use aura_exec_tools::{Sandbox, Tool, ToolContext};
use std::future::Future;

/// Finish the turn `agent` runs.
async fn finish(state: &mut LoopState<'_>, done: &mut mpsc::Receiver<WorkDone>, agent: AgentId) {
    let finished = next_done(done).await;
    assert_eq!(finished.agent_id, agent);
    handle_work_done(state, finished).await;
}

/// Run `call` while the loop answers the one mode ask it sends.
async fn served<T>(hub: &AgentHub, state: &mut LoopState<'_>, call: impl Future<Output = T>) -> T {
    let (sender, mut asks) = mpsc::unbounded_channel();
    *lock(&hub.loop_work.mode_asks) = Some(sender);
    let (answer, ()) = tokio::join!(call, async {
        asks.recv().await.unwrap().handle(state).await;
    });
    answer
}

/// `agent` calls the mode tool `kind` through its kernel's tool, and the
/// loop answers. Returns whether the call went well and what it said.
async fn call(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    agent: AgentId,
    kind: ModeToolKind,
) -> (bool, String) {
    let link = HubLink::default();
    link.set(&fixture.hub);
    let tool = ModeTool::new(link, kind);
    let dir = TempDir::new().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(agent);
    let run = tool.execute(&ctx, serde_json::json!({}));
    let result: ToolResult = served(&fixture.hub, state, run).await.unwrap();
    let said = if result.ok {
        &result.stdout
    } else {
        &result.stderr
    };
    (result.ok, String::from_utf8_lossy(said).into_owned())
}

/// Whether the kernel of idle `agent` holds a code edit back as plan
/// mode does.
async fn edit_held_back(state: &LoopState<'_>, agent: AgentId) -> bool {
    let proposal = ToolProposal::new(
        "toolu_edit",
        "write_file",
        serde_json::json!({ "path": "src/lib.rs", "content": "fn main() {}" }),
    );
    let tx = aura_core_types::Transaction::tool_proposal(agent, &proposal).unwrap();
    let result = state.idle[&agent].kernel.process_direct(tx).await.unwrap();
    let output = result.tool_output.expect("a tool output").content;
    output.contains("Plan mode")
}

/// A member of a channel, at `yolo`, whose typed task is being planned:
/// in plan mode, at `Planning`, its turn over.
async fn planning_member(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    links: &mpsc::Sender<auth::LinkOutcome>,
) -> AgentId {
    let member = fixture.second;
    channel_with_member(fixture).await;
    state.hub.set_permissions(member, yolo());
    let task = message(member, "Collapse the members' subagents", true);
    handle_ui_event(state, task, links).await;
    finish(state, done, member).await;
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Planning));
    assert_eq!(state.hub.mode_of(member), PermissionMode::Plan);
    member
}

#[tokio::test]
async fn a_planning_member_leaves_plan_mode_on_its_own_and_its_task_builds() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let member = planning_member(&fixture, &mut state, &mut done, &links).await;
    assert!(
        edit_held_back(&state, member).await,
        "plan mode holds its edits back"
    );
    let _ = drain(&mut commands);

    let (ok, said) = call(&fixture, &mut state, member, ModeToolKind::Exit).await;
    assert!(ok, "{said}");
    assert!(said.starts_with("You left plan mode"), "{said}");
    assert!(said.contains("ship it with `git_ship`"), "{said}");

    assert_eq!(state.hub.mode_of(member), PermissionMode::Agent);
    assert_eq!(
        state.hub.factory_flows.stage(member),
        Some(Stage::Building),
        "what it builds is shipped and reported as a planned build is"
    );
    assert!(
        !edit_held_back(&state, member).await,
        "its kernel enforces the new mode from its next call"
    );
    let shown = drain(&mut commands);
    let hex = member.to_hex();
    assert!(
        shown.iter().any(|(to, command)| to.as_deref() == Some(&hex)
            && matches!(command, UiCommand::SetMode(PermissionMode::Agent))),
        "its chat shows the mode"
    );

    // Leaving again changes nothing, and says so.
    let (ok, said) = call(&fixture, &mut state, member, ModeToolKind::Exit).await;
    assert!(ok && said.contains("nothing changed"), "{said}");
    assert_eq!(state.hub.factory_flows.stage(member), Some(Stage::Building));
}

#[tokio::test]
async fn a_member_enters_plan_mode_on_its_own_and_plans_its_task_from_there() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let member = planning_member(&fixture, &mut state, &mut done, &links).await;
    call(&fixture, &mut state, member, ModeToolKind::Exit).await;
    assert_eq!(state.hub.mode_of(member), PermissionMode::Agent);

    let (ok, said) = call(&fixture, &mut state, member, ModeToolKind::Enter).await;
    assert!(ok, "{said}");
    assert!(said.starts_with("You are in plan mode now."), "{said}");
    assert!(
        said.contains("<plan_mode>") && said.contains("built right after this turn"),
        "the rules its turn's prompt was written without: {said}"
    );
    assert_eq!(state.hub.mode_of(member), PermissionMode::Plan);
    assert_eq!(
        state.hub.factory_flows.stage(member),
        Some(Stage::Planning),
        "the plan it writes is built right after the turn"
    );
    assert!(edit_held_back(&state, member).await);

    let (ok, said) = call(&fixture, &mut state, member, ModeToolKind::Enter).await;
    assert!(ok && said.contains("already in plan mode"), "{said}");
}

#[tokio::test]
async fn modes_the_user_chose_and_agents_that_dont_work_are_left_as_they_are() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let own = fixture.first;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);

    // Read-only is the user's to leave: planning is no way around it.
    let read_only = UiEvent::SetMode {
        agent_id: own.to_hex(),
        mode: PermissionMode::ReadOnly,
    };
    handle_ui_event(&mut state, read_only, &links).await;
    let (ok, said) = call(&fixture, &mut state, own, ModeToolKind::Enter).await;
    assert!(!ok && said.contains("only they change it"), "{said}");
    let (ok, said) = call(&fixture, &mut state, own, ModeToolKind::Exit).await;
    assert!(ok && said.contains("nothing changed"), "{said}");
    assert_eq!(state.hub.mode_of(own), PermissionMode::ReadOnly);

    // A coordinator hands the planning out.
    let refused = self_switch::handle(&mut state, coordinator, ModeToolKind::Enter).await;
    assert!(
        refused.is_err_and(|why| why.contains("`assign`")),
        "a coordinator never plans itself"
    );
    assert_eq!(state.hub.mode_of(coordinator), PermissionMode::Agent);
    assert!(!self_switch::switches_own_mode(&state.hub, coordinator));
    assert!(self_switch::switches_own_mode(&state.hub, fixture.second));
}

#[tokio::test]
async fn an_ask_with_no_loop_running_is_refused_instead_of_waiting() {
    let (fixture, _commands) = fixture();
    let refused = mode_tools::ask(&fixture.hub, fixture.second, ModeToolKind::Exit).await;
    assert!(
        refused.is_err_and(|why| why.contains("event loop isn't running")),
        "no loop took the ask"
    );
}

#[tokio::test]
async fn a_cloud_member_leaves_plan_mode_through_its_hub() {
    use crate::cloud::hub::HubIntegrations;
    use crate::event_loop::channels::surface::ChannelHubTools;
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    channel_with_member(&fixture).await;
    let dir = TempDir::new().unwrap();
    let cloud = super::model_picker::placed(member, dir.path());
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(Arc::clone(&cloud));
    let tools = ChannelHubTools::new(&fixture.hub, Arc::downgrade(&cloud));
    let hex = member.to_hex();
    let offered: Vec<String> = (tools.tools_for(&hex).into_iter())
        .map(|tool| tool.name)
        .collect();
    for tool in ["enter_plan_mode", "exit_plan_mode"] {
        assert!(offered.iter().any(|name| name == tool), "{offered:?}");
    }

    // Its task plans, as the factory left it: its machine has the
    // plan-mode prompt, and no kernel here to switch.
    let hub = Arc::clone(&fixture.hub);
    let approval = hub.permissions_of(member).approval;
    hub.set_permissions(member, Permissions::new(PermissionMode::Plan, approval));
    hub.factory_flows.assign(member);
    hub.factory_flows.begin(member);
    let _ = drain(&mut commands);

    let left = tools.call(&hex, "exit_plan_mode", serde_json::json!({}));
    let left = served(&fixture.hub, &mut state, left).await.unwrap();
    assert_eq!(left["mode"], "agent", "{left}");
    assert_eq!(hub.mode_of(member), PermissionMode::Agent);
    assert_eq!(hub.factory_flows.stage(member), Some(Stage::Building));
    assert!(
        hub.cloud_turn(member)
            .system_prompt
            .is_none_or(|prompt| !prompt.contains("<plan_mode>")),
        "its next turn's prompt follows"
    );

    let back = tools.call(&hex, "enter_plan_mode", serde_json::json!({}));
    let back = served(&fixture.hub, &mut state, back).await.unwrap();
    assert_eq!(back["mode"], "plan", "{back}");
    assert_eq!(hub.mode_of(member), PermissionMode::Plan);
    assert_eq!(hub.factory_flows.stage(member), Some(Stage::Planning));

    let named = tools.call(&hex, "exit_plan_mode", serde_json::json!({"agent_id": "x"}));
    let refused = named.await.unwrap_err();
    assert!(refused.contains("takes no arguments"), "{refused}");
}
