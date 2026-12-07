//! Model and thinking-level selection handlers, plus chat system lines.

use crate::event_loop::LoopState;
use aura_ui::events::{MessageData, MessageRole};
use aura_ui::UiCommand;
use tracing::{info, warn};

impl LoopState<'_> {
    /// Resolve against the receiver, not the chat which happens to be open.
    pub(crate) fn model_choice(&self, agent: aura_core_types::AgentId) -> Option<String> {
        self.scoped_model_choice(agent).map(|(model, _)| model)
    }

    fn scoped_model_choice(
        &self,
        agent: aura_core_types::AgentId,
    ) -> Option<(String, &'static str)> {
        use crate::event_loop::subagents::lock;
        let coordinator = || {
            let store = self.hub.channels.as_ref()?;
            let channel = store.channel_of(&agent).ok()??;
            Some(store.get(&channel).ok()??.coordinator)
        };
        self.models
            .pick(agent)
            .map(|id| (id.to_owned(), "explicit selection for this chat"))
            .or_else(|| {
                Some((
                    self.models.pick(coordinator()?)?.to_owned(),
                    "inherited channel coordinator selection",
                ))
            })
            .or_else(|| {
                let registry = lock(&self.hub.registry);
                let name = registry.find(agent)?.definition.as_deref()?;
                Some((
                    lock(&self.hub.definitions).get(name)?.model.clone()?,
                    "agent definition default",
                ))
            })
    }

    /// Carry out an agent's picker tool call for `caller`: show its
    /// next-turn model, pin it to an exact, runnable picker entry, or drop
    /// its own pick. A tool call never changes which chat is focused or
    /// which model an in-flight turn uses.
    pub(crate) async fn model_picker(
        &mut self,
        caller: aura_core_types::AgentId,
        action: &crate::event_loop::model_tools::PickerAction,
    ) -> Result<serde_json::Value, String> {
        use crate::event_loop::model_tools::PickerAction;
        match action {
            PickerAction::List => {}
            PickerAction::Select(id) => {
                self.runnable_option(caller, id)?;
                self.models.select_for(caller, id)?;
                info!(agent = %caller, model = %id, "An agent selected its model");
                self.show_focused_choice().await;
            }
            PickerAction::FollowDefault => {
                self.models.clear_for(caller);
                info!(agent = %caller, "An agent dropped its model selection");
                self.show_focused_choice().await;
            }
        }
        let models = self.dispatch_models(caller);
        let scope = self
            .scoped_model_choice(caller)
            .map_or("application default", |(_, scope)| scope);
        Ok(serde_json::json!({
            "current": models.current(),
            "turn_model": models.turn_model(),
            "scope": scope,
            "options": self.picker_options(caller),
        }))
    }

    /// The picker's choices as `caller` may take them: a cloud agent's
    /// machine runs no local model.
    fn picker_options(
        &self,
        caller: aura_core_types::AgentId,
    ) -> Vec<aura_ui::events::ModelOptionView> {
        let cloud = self.cloud.is_cloud(caller);
        let mut options = self.dispatch_models(caller).picker_options();
        for option in &mut options {
            option.available &= !(cloud && option.local);
        }
        options
    }

    /// Refuse `id` unless it is a picker entry `caller` can run now.
    fn runnable_option(&self, caller: aura_core_types::AgentId, id: &str) -> Result<(), String> {
        let option = self
            .picker_options(caller)
            .into_iter()
            .find(|option| option.id == id)
            .ok_or_else(|| format!("Model is not in the picker: {id}. Call list_models."))?;
        if option.available {
            Ok(())
        } else {
            Err(format!("Model is not available to you now: {id}"))
        }
    }

    /// Show the focused chat's model again after another chat's pick
    /// changed: the focused chat may inherit that pick, or have its own.
    async fn show_focused_choice(&mut self) {
        let focused = self.model_choice(self.active);
        self.models.show_choice(focused);
        let _ = self.commands.send(self.models.ui_command()).await;
    }

    pub(crate) fn dispatch_context(&self, agent: aura_core_types::AgentId, model: &str) -> String {
        let scope = self
            .scoped_model_choice(agent)
            .map_or("application default", |(_, scope)| scope);
        format!("Turn model: {model} ({scope}). A channel coordinator's selection applies to unpinned members, not members with explicit selections or unrelated chats.")
    }

    pub(crate) fn dispatch_models(
        &self,
        agent: aura_core_types::AgentId,
    ) -> crate::model_selection::ModelSelection {
        self.models.for_choice(self.model_choice(agent).as_deref())
    }
}

/// A system line for the chat.
pub(crate) fn system_message(content: String) -> UiCommand {
    UiCommand::ShowMessage(MessageData {
        role: MessageRole::System,
        content,
        is_streaming: false,
        timestamp_ms: None,
        command: None,
        command_dir: None,
        activity: None,
        model: None,
        usage: None,
        sources: Vec::new(),
        boot: None,
        attachments: Vec::new(),
        origin: None,
        moved: None,
    })
}

pub(in crate::event_loop) async fn show_system_message(state: &LoopState<'_>, content: String) {
    let _ = state.commands.send(system_message(content)).await;
}

/// Probe the local model server, publish the model list, and explain how
/// to get the local default running when it isn't.
pub(in crate::event_loop) async fn announce_models(state: &mut LoopState<'_>) {
    state.models.refresh_local().await;
    state.auth.refresh_plan_tiers().await;
    let summary = crate::event_loop::auth::auth_summary(
        &state.auth,
        state.agent_loop.config_mut().auth_token.as_deref(),
    );
    state.models.set_auth(summary);
    if let Some(note) = state.models.refresh_plans(state.auth.as_ref()).await {
        show_system_message(state, note).await;
    }
    state.models.refresh_route(state.agent_loop.config_mut());
    let choice = state.model_choice(state.active);
    state.models.show_choice(choice);
    let _ = state.commands.send(state.models.ui_command()).await;
    if let Some(hint) = state.dispatch_models(state.active).local_hint() {
        show_system_message(state, hint).await;
    }
}

pub(in crate::event_loop) async fn handle_select_model(state: &mut LoopState<'_>, id: &str) {
    let typed = id.trim();
    if needs_local_probe(&state.models, typed) {
        state.models.refresh_local().await;
    }
    match state.models.select_for(state.active, typed) {
        Ok(()) => {
            info!(model = %state.models.current(), typed, "Model selected");
            let models = state.dispatch_models(state.active);
            let display = models.display();
            let message = if state.models.current().eq_ignore_ascii_case(typed) {
                format!("Model: {display}")
            } else {
                format!("Model: {display} — matched \"{typed}\"")
            };
            let _ = state.commands.send(UiCommand::ShowSuccess(message)).await;
            if let Some(hint) = models.local_hint() {
                show_system_message(state, hint).await;
            }
        }
        Err(problem) => {
            let _ = state.commands.send(UiCommand::ShowWarning(problem)).await;
        }
    }
    let _ = state.commands.send(state.models.ui_command()).await;
}

/// Whether selecting `typed` should first re-probe the local server,
/// which can take a few seconds: for `gate` (whose pick may be local), a
/// local id, and an alias that names no model or a local one among the
/// models listed now (a local model is listed only once the server was
/// probed with it installed). A cloud alias such as `opus` or a cloud id
/// switches without waiting.
fn needs_local_probe(models: &crate::model_selection::ModelSelection, typed: &str) -> bool {
    use aura_model::model_catalog::{backend_for, ModelBackend, GATE_MODEL_ID};
    let is_local = |id: &str| backend_for(id) == ModelBackend::Local;
    typed.eq_ignore_ascii_case(GATE_MODEL_ID)
        || is_local(typed)
        || (crate::model_selection::may_be_alias(typed)
            && models.resolve(typed).is_none_or(|id| is_local(&id)))
}

/// `/model fallback [zos|off|default]` for the agent on screen: report
/// where its `claude/*` calls go at the plan's limit, set it, or have it
/// follow the default again.
pub(in crate::event_loop) async fn handle_set_plan_fallback(
    state: &mut LoopState<'_>,
    value: Option<&str>,
) {
    let command = plan_fallback_reply(state, value);
    let _ = state.commands.send(command).await;
}

/// The word of `/model fallback default`, which drops the agent's own
/// choice.
const FOLLOW_DEFAULT: &str = "default";

/// Whether zOS is signed in, so a plan-limit fallback to it can run.
pub(in crate::event_loop) fn zos_signed_in(state: &LoopState<'_>) -> bool {
    state.auth.vault().zos_session().is_some() || state.agent_loop.config().auth_token.is_some()
}

/// What `/model fallback` with `value` does and says.
fn plan_fallback_reply(state: &LoopState<'_>, value: Option<&str>) -> UiCommand {
    use aura_model::PlanLimitFallback;
    let agent = state.active;
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return system_message(plan_fallback_status(state));
    };
    if value.eq_ignore_ascii_case(FOLLOW_DEFAULT) {
        return follow_default_reply(state);
    }
    let Some(fallback) = PlanLimitFallback::parse(value) else {
        return UiCommand::ShowWarning(format!(
            "Unknown plan-limit fallback: {value}. Use zos, off or default."
        ));
    };
    if let Err(e) = state.hub.choose_plan_fallback(agent, fallback) {
        warn!(agent = %agent, error = %e, "Could not keep the plan-limit fallback");
        return UiCommand::ShowWarning(format!(
            "Plan-limit fallback: {}, but it could not be saved ({e}), so it lasts until the \
             app restarts.",
            fallback.as_str()
        ));
    }
    info!(agent = %agent, fallback = fallback.as_str(), "Plan-limit fallback set");
    match fallback {
        PlanLimitFallback::Zos if !zos_signed_in(state) => UiCommand::ShowWarning(
            "Plan-limit fallback: zos, but zOS is not signed in, so a Claude plan limit still \
             ends the turn. Sign in with /login."
                .to_string(),
        ),
        PlanLimitFallback::Zos => UiCommand::ShowSuccess(
            "Plan-limit fallback: zos. At the Claude plan's limit this agent continues on \
             zOS credits until the plan resets."
                .to_string(),
        ),
        PlanLimitFallback::Off => UiCommand::ShowSuccess(
            "Plan-limit fallback: off. A Claude plan limit ends the turn.".to_string(),
        ),
    }
}

/// What `/model fallback` alone says: where the agent on screen's calls
/// go at the plan's limit, and whether that is its own choice or the
/// default.
fn plan_fallback_status(state: &LoopState<'_>) -> String {
    let fallbacks = &state.hub.status.plan_fallbacks;
    let agent = state.active;
    let whose = if fallbacks.is_chosen(agent) {
        "this agent's own choice, kept across restarts; `/model fallback default` follows \
         the default again"
    } else {
        "this agent follows the default (AURA_PLAN_LIMIT_FALLBACK)"
    };
    format!(
        "Plan-limit fallback: {} ({whose}). `/model fallback zos` continues a claude/* model \
         on its aura-router twin, billed to zOS, once the Claude plan's limit is reached; \
         `/model fallback off` stops there.",
        fallbacks.of(agent).as_str()
    )
}

/// `/model fallback default`: drop the agent on screen's own choice, so
/// it follows `AURA_PLAN_LIMIT_FALLBACK` again, after a restart too.
fn follow_default_reply(state: &LoopState<'_>) -> UiCommand {
    let agent = state.active;
    let saved = state.hub.follow_default_plan_fallback(agent);
    let now = state.hub.status.plan_fallbacks.of(agent).as_str();
    if let Err(e) = saved {
        warn!(agent = %agent, error = %e, "Could not drop the kept plan-limit fallback");
        return UiCommand::ShowWarning(format!(
            "Plan-limit fallback: follows the default (AURA_PLAN_LIMIT_FALLBACK), now {now}, \
             but its kept choice could not be dropped ({e}), so it comes back when the app \
             restarts."
        ));
    }
    info!(agent = %agent, fallback = now, "Plan-limit fallback follows the default");
    UiCommand::ShowSuccess(format!(
        "Plan-limit fallback: follows the default (AURA_PLAN_LIMIT_FALLBACK), now {now}."
    ))
}

/// Pin the thinking level of the next turns to `level`, or hand it back
/// to each model for `None`.
pub(in crate::event_loop) async fn handle_set_thinking(
    state: &mut LoopState<'_>,
    level: Option<&str>,
) {
    let command = match state
        .models
        .set_thinking(state.agent_loop.config_mut(), level)
    {
        Ok(()) => {
            let shown = state.models.thinking_display();
            info!(thinking = shown, "Thinking level set");
            UiCommand::ShowSuccess(format!("Thinking: {shown}"))
        }
        Err(problem) => UiCommand::ShowWarning(problem),
    };
    let _ = state.commands.send(command).await;
    let _ = state.commands.send(state.models.ui_command()).await;
}
