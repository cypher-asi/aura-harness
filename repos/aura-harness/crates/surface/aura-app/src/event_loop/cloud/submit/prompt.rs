//! Start an accepted cloud prompt once its model route is authorized.

use super::super::forward::{chat_reload, Titles, TurnExtras, WaitingMark};
use super::super::*;
use crate::cloud::hub::TurnAsk;
use crate::event_loop::turns::Prompt;

pub(super) struct ReadyTurn {
    pub(super) ask: TurnAsk,
    /// The prompt's files, by where the upload store keeps them
    pub(super) uploads: Vec<crate::cloud::hub::TurnUpload>,
    pub(super) linked: Vec<aura_core_auth::ProviderKind>,
}

pub(super) async fn begin_turn(
    state: &mut LoopState<'_>,
    hub: &Arc<CloudHub>,
    agent: AgentId,
    ui: AgentUi,
    prompt: Prompt,
    mut ready: ReadyTurn,
) {
    let (title_model, titles) = super::turn_titles(
        state,
        hub,
        agent,
        &prompt,
        &ready.linked,
        ready.ask.model.as_deref(),
    )
    .await;
    if let Some(peers) = crate::event_loop::inbox::reach_of(&state.hub, agent).await {
        hub.set_reach(agent, peers);
    }
    let extras = prompt_extras(state, agent, &ui, titles, &ready.ask);
    crate::event_loop::factory::hooks::plan_first_in_cloud(state, agent, &prompt).await;
    state.hub.factory_flows.note_prompt(agent, &prompt.text);
    super::board::begin(&state.hub, agent, &prompt).await;
    crate::event_loop::swarm_log::turn_started(&state.hub, agent, &prompt, true);
    state
        .cloud
        .shared
        .turn_prompts
        .lock()
        .insert(agent, prompt.clone());
    let ask = TurnAsk {
        resume_existing: prompt.resumes_existing(),
        uploads: std::mem::take(&mut ready.uploads),
        origin: Some(prompt.origin),
        prompt: super::with_restore_note(agent, prompt.text),
        title_model,
        ..ready.ask
    };
    super::start_turn(state, hub, agent, ui, ask, extras).await;
}

fn prompt_extras(
    state: &LoopState<'_>,
    agent: AgentId,
    ui: &AgentUi,
    titles: Option<Titles>,
    ask: &TurnAsk,
) -> TurnExtras {
    TurnExtras {
        said: String::new(),
        copy_failed: None,
        titles,
        context_limit: ask
            .model
            .as_deref()
            .map(aura_engine::context_window_for_model),
        reload: Some(chat_reload(Arc::clone(&state.hub), ui.clone(), agent)),
        from_record: false,
        waiting: Some(WaitingMark {
            hub: Arc::clone(&state.hub),
            agent,
        }),
        cut_short: None,
    }
}
