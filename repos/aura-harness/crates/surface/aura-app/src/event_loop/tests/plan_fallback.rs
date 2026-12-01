//! The plan-limit fallback in the app: `/model fallback` sets an agent's
//! choice, which a restart keeps, its turns carry it, and a call on the
//! zOS twin shows in the chat once and on the agent's row, for local and
//! cloud turns alike.

use super::*;
use crate::cloud::RemoteEvent;
use crate::event_loop::agent_events::{forward_agent_events, AgentUi, TurnPlan};
use crate::event_loop::plan_mode::Build;
use crate::event_loop::subagents::PlanFallbacks;
use crate::event_loop::tasks::TaskBoard;
use aura_agent::{AgentLoopEvent, PlanFallbackNotice, PROGRESS_PLAN_FALLBACK};
use aura_model::plan_fallback::ROW_TEXT;
use aura_model::PlanLimitFallback;

/// A notice of a call on the twin until an hour from now, or back on the
/// plan.
fn notice(restored: bool) -> PlanFallbackNotice {
    PlanFallbackNotice {
        model: "claude/claude-opus-4-7".to_string(),
        twin: "aura-claude-opus-4-7".to_string(),
        until: aura_core_types::time::now_ms() / 1000 + 3600,
        restored,
    }
}

fn progress(notice: &PlanFallbackNotice) -> AgentLoopEvent {
    AgentLoopEvent::Progress {
        stage: PROGRESS_PLAN_FALLBACK.to_string(),
        tool_name: None,
        elapsed_ms: None,
        message: Some(serde_json::to_string(notice).unwrap()),
    }
}

/// How many of `agent`'s chat commands in `shown` say it continues on
/// zOS credits, and how many that it is back on the plan.
fn chat_lines(shown: &[(Option<String>, UiCommand)], agent: AgentId) -> (usize, usize) {
    let mine = || {
        shown
            .iter()
            .filter(move |(to, _)| to.as_deref() == Some(agent.to_hex().as_str()))
    };
    let on_twin = mine()
        .filter(|(_, c)| matches!(c, UiCommand::ShowWarning(text) if text.starts_with(ROW_TEXT)))
        .count();
    let back = mine()
        .filter(|(_, c)| {
            matches!(c, UiCommand::ShowMessage(m) if m.content.contains("back on the Claude plan"))
        })
        .count();
    (on_twin, back)
}

/// `agent`'s row in the last agent list `shown`.
fn row(
    shown: &[(Option<String>, UiCommand)],
    agent: AgentId,
) -> Option<aura_ui::events::AgentSummary> {
    shown.iter().rev().find_map(|(_, c)| match c {
        UiCommand::SetAgents(agents) => agents.iter().find(|a| a.id == agent.to_hex()).cloned(),
        _ => None,
    })
}

#[tokio::test]
async fn a_local_turn_on_the_twin_says_so_once_and_marks_the_row() {
    let (fixture, mut commands) = fixture();
    let agent = fixture.first;
    let link = crate::event_loop::HubLink::default();
    link.set(&fixture.hub);
    let (tx, rx) = mpsc::channel(16);
    let on_twin = notice(false);
    for event in [
        progress(&on_twin),
        progress(&on_twin),
        progress(&notice(true)),
    ] {
        tx.send(event).await.unwrap();
    }
    drop(tx);
    let plan = TurnPlan {
        agent,
        tasks: Arc::new(TaskBoard::default()),
        workspace: fixture.workspace.clone(),
        building: None,
        build: Build::WhenAsked,
        hub: link,
    };
    let ui = AgentUi::new(fixture.commands_tx.clone(), agent);
    let _ = drain(&mut commands);
    forward_agent_events(rx, ui, None, None, plan, None).await;
    let shown = drain(&mut commands);
    assert_eq!(
        chat_lines(&shown, agent),
        (1, 1),
        "said once each: {shown:?}"
    );
    assert_eq!(
        fixture.hub.status.plan_fallbacks.row_text(agent, 0),
        None,
        "back"
    );
}

#[tokio::test]
async fn the_row_says_so_until_the_plan_resets() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    let agent = fixture.first;
    let on_twin = notice(false);
    assert!(state.hub.status.plan_fallbacks.note(agent, &on_twin));
    let _ = drain(&mut commands);
    crate::event_loop::agents::send_agent_list(&state).await;
    let shown = drain(&mut commands);
    assert_eq!(
        row(&shown, agent)
            .expect("its row")
            .plan_fallback
            .as_deref(),
        Some(ROW_TEXT)
    );
    assert_eq!(
        state
            .hub
            .status
            .plan_fallbacks
            .row_text(agent, on_twin.until),
        None,
        "past the reset the mark is gone"
    );
    crate::event_loop::agents::send_agent_list(&state).await;
    let shown = drain(&mut commands);
    assert_eq!(row(&shown, agent).expect("its row").plan_fallback, None);
}

#[tokio::test]
async fn a_cloud_turn_on_the_twin_says_so_once_and_marks_the_row() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let hub = Arc::clone(&fixture.hub);
    let (tx, mut rx) = mpsc::channel(8);
    let ui = AgentUi::new(fixture.commands_tx.clone(), member);
    let on_twin = notice(false);
    tx.send(RemoteEvent::PlanFallback(on_twin.clone()))
        .await
        .unwrap();
    tx.send(RemoteEvent::PlanFallback(on_twin)).await.unwrap();
    drop(tx);
    let _ = drain(&mut commands);
    crate::event_loop::cloud::forward::forward_marking_waits(
        Arc::clone(&hub),
        member,
        &ui,
        &mut rx,
    )
    .await;
    let shown = drain(&mut commands);
    assert_eq!(chat_lines(&shown, member), (1, 0), "{shown:?}");
    assert_eq!(
        hub.status.plan_fallbacks.row_text(member, 0).as_deref(),
        Some(ROW_TEXT)
    );
}

#[tokio::test]
async fn model_fallback_sets_the_agents_choice_its_turns_carry() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let agent = state.active;
    assert_eq!(
        state.hub.status.plan_fallbacks.of(agent),
        PlanLimitFallback::Off
    );

    let set = |value: &str| UiEvent::SetPlanFallback(Some(value.to_string()));
    handle_ui_event(&mut state, set("zos"), &links).await;
    assert_eq!(
        state.hub.status.plan_fallbacks.of(agent),
        PlanLimitFallback::Zos
    );
    let (config, _) = state.hub.agent_turn(agent, None, &fixture.workspace);
    assert_eq!(config.plan_limit_fallback, Some(PlanLimitFallback::Zos));
    let ask = state.hub.cloud_turn(agent);
    assert_eq!(ask.plan_limit_fallback.as_deref(), Some("zos"));
    let other = fixture.second;
    assert_eq!(
        state.hub.cloud_turn(other).plan_limit_fallback.as_deref(),
        Some("off"),
        "only the agent on screen"
    );

    let _ = drain(&mut commands);
    handle_ui_event(&mut state, set("sometimes"), &links).await;
    let warned = drain(&mut commands).into_iter().any(|(_, c)| {
        matches!(c, UiCommand::ShowWarning(text) if text.contains("Unknown plan-limit fallback"))
    });
    assert!(warned);
    assert_eq!(
        state.hub.status.plan_fallbacks.of(agent),
        PlanLimitFallback::Zos
    );

    handle_ui_event(&mut state, set("off"), &links).await;
    assert_eq!(
        state.hub.status.plan_fallbacks.of(agent),
        PlanLimitFallback::Off
    );
}

#[tokio::test]
async fn a_model_fallback_choice_survives_a_restart() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let set = |value: &str| UiEvent::SetPlanFallback(Some(value.to_string()));
    let (on, off) = (fixture.first, fixture.second);
    state.active = on;
    handle_ui_event(&mut state, set("zos"), &links).await;
    state.active = off;
    handle_ui_event(&mut state, set("off"), &links).await;
    let (never, data_dir) = {
        let mut registry = fixture.hub.registry.lock().unwrap();
        let never = registry.create(None).unwrap().agent_id();
        (never, registry.data_dir().to_path_buf())
    };

    // A new process: the registry read again from the same data, and the
    // choices put back as `AgentHub::new` does, under a default of zos as
    // `AURA_PLAN_LIMIT_FALLBACK=zos` gives.
    let registry = AgentRegistry::load_or_init_in(&data_dir, &fixture.workspace).unwrap();
    let restarted = PlanFallbacks::new(PlanLimitFallback::Zos);
    restarted.restore(PlanFallbacks::saved(&registry));
    assert_eq!(restarted.of(on), PlanLimitFallback::Zos);
    assert_eq!(
        restarted.of(off),
        PlanLimitFallback::Off,
        "its choice of off wins over the default"
    );
    assert!(restarted.is_chosen(off));
    assert_eq!(restarted.of(never), PlanLimitFallback::Zos, "the default");
    assert!(!restarted.is_chosen(never));
}

#[tokio::test]
async fn a_cleared_model_fallback_follows_the_default_after_a_restart() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let agent = state.active;
    let set = |value: &str| UiEvent::SetPlanFallback(Some(value.to_string()));
    handle_ui_event(&mut state, set("off"), &links).await;
    assert!(state.hub.status.plan_fallbacks.is_chosen(agent));

    handle_ui_event(&mut state, set("Default"), &links).await;
    let fallbacks = &state.hub.status.plan_fallbacks;
    assert!(!fallbacks.is_chosen(agent), "it follows the default now");
    let (config, _) = state.hub.agent_turn(agent, None, &fixture.workspace);
    assert_eq!(config.plan_limit_fallback, Some(fallbacks.of(agent)));
    let _ = drain(&mut commands);
    handle_ui_event(&mut state, UiEvent::SetPlanFallback(None), &links).await;
    let says_default = drain(&mut commands).into_iter().any(|(_, c)| {
        matches!(c, UiCommand::ShowMessage(m) if m.content.contains("follows the default"))
    });
    assert!(
        says_default,
        "`/model fallback` says it follows the default"
    );

    // A new process under `AURA_PLAN_LIMIT_FALLBACK=zos`: the dropped
    // choice of off does not come back, so the agent gets zos.
    let data_dir = fixture
        .hub
        .registry
        .lock()
        .unwrap()
        .data_dir()
        .to_path_buf();
    let registry = AgentRegistry::load_or_init_in(&data_dir, &fixture.workspace).unwrap();
    let restarted = PlanFallbacks::new(PlanLimitFallback::Zos);
    restarted.restore(PlanFallbacks::saved(&registry));
    assert_eq!(restarted.of(agent), PlanLimitFallback::Zos);
    assert!(!restarted.is_chosen(agent));
}
