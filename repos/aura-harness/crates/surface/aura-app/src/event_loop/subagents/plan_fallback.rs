//! Each agent's plan-limit fallback ([`aura_model::plan_fallback`]):
//! where its `claude/*` calls go once the Claude plan's limit is reached,
//! and, for its rows, whether they run on their zOS twins now.
//!
//! The default is `AURA_PLAN_LIMIT_FALLBACK`, read at startup. An agent's
//! `/model fallback` choice wins over it, `zos` and `off` alike, and is
//! kept on the agent's registry row (the `agents` family of the
//! agent-state database), so it is back after a restart
//! ([`PlanFallbacks::saved`]). `/model fallback default` drops the choice
//! there and in memory, so the agent follows the default again, after a
//! restart too. A row's mark lasts until the plan's reset time, or until
//! a call says it went back to the plan; it is not kept.

use super::{lock, AgentHub};
use crate::agent_registry::{AgentRegistry, AgentRegistryError};
use crate::event_loop::agent_events::AgentUi;
use aura_core_types::AgentId;
use aura_model::plan_fallback::ROW_TEXT;
use aura_model::{PlanFallbackNotice, PlanLimitFallback};
use std::collections::HashMap;
use std::sync::Mutex;

/// The agents' plan-limit fallbacks and the marks on their rows.
pub(crate) struct PlanFallbacks {
    default: PlanLimitFallback,
    chosen: Mutex<HashMap<AgentId, PlanLimitFallback>>,
    /// Agents whose calls run on their twins, until when (Unix seconds)
    marks: Mutex<HashMap<AgentId, u64>>,
}

impl Default for PlanFallbacks {
    fn default() -> Self {
        Self::new(PlanLimitFallback::from_env())
    }
}

impl PlanFallbacks {
    /// Fallbacks that are `default` for agents that chose none.
    pub(crate) fn new(default: PlanLimitFallback) -> Self {
        Self {
            default,
            chosen: Mutex::default(),
            marks: Mutex::default(),
        }
    }

    /// `agent`'s fallback: its own, else the default.
    pub(crate) fn of(&self, agent: AgentId) -> PlanLimitFallback {
        lock(&self.chosen)
            .get(&agent)
            .copied()
            .unwrap_or(self.default)
    }

    /// Whether `agent`'s fallback is its own rather than the default.
    pub(crate) fn is_chosen(&self, agent: AgentId) -> bool {
        lock(&self.chosen).contains_key(&agent)
    }

    /// Set `agent`'s own fallback.
    pub(crate) fn choose(&self, agent: AgentId, fallback: PlanLimitFallback) {
        lock(&self.chosen).insert(agent, fallback);
    }

    /// Drop `agent`'s own fallback: it follows the default again.
    pub(crate) fn clear(&self, agent: AgentId) {
        lock(&self.chosen).remove(&agent);
    }

    /// The choices kept on `registry`'s agents, for [`Self::restore`].
    pub(crate) fn saved(registry: &AgentRegistry) -> Vec<(AgentId, PlanLimitFallback)> {
        registry
            .agents()
            .iter()
            .filter_map(|agent| Some((agent.agent_id(), agent.plan_limit_fallback()?)))
            .collect()
    }

    /// Put back the agents' kept `choices`; each wins over the default.
    pub(crate) fn restore(&self, choices: Vec<(AgentId, PlanLimitFallback)>) {
        lock(&self.chosen).extend(choices);
    }

    /// Note what `notice` says of `agent`'s calls. Returns whether its
    /// row changes, which is also when its chat should hear of it.
    pub(crate) fn note(&self, agent: AgentId, notice: &PlanFallbackNotice) -> bool {
        let mut marks = lock(&self.marks);
        if notice.restored {
            return marks.remove(&agent).is_some();
        }
        marks.insert(agent, notice.until) != Some(notice.until)
    }

    /// What `agent`'s row says at `now` (Unix seconds) while its calls
    /// run on their twins; a mark past its reset time is dropped.
    pub(crate) fn row_text(&self, agent: AgentId, now: u64) -> Option<String> {
        let mut marks = lock(&self.marks);
        match marks.get(&agent) {
            Some(until) if now < *until => Some(ROW_TEXT.to_string()),
            Some(_) => {
                marks.remove(&agent);
                None
            }
            None => None,
        }
    }
}

impl AgentHub {
    /// Make `fallback` `agent`'s own and keep it on its registry row, so
    /// it outlasts a restart. The choice applies from now even when it
    /// can't be kept; the error says why it wasn't.
    pub(crate) fn choose_plan_fallback(
        &self,
        agent: AgentId,
        fallback: PlanLimitFallback,
    ) -> Result<(), AgentRegistryError> {
        self.status.plan_fallbacks.choose(agent, fallback);
        lock(&self.registry).set_plan_limit_fallback(agent, Some(fallback))
    }

    /// Drop `agent`'s own fallback, here and on its registry row, so it
    /// follows the default again, also after a restart. It follows the
    /// default from now even when the row can't be written; the error
    /// says why it wasn't.
    pub(crate) fn follow_default_plan_fallback(
        &self,
        agent: AgentId,
    ) -> Result<(), AgentRegistryError> {
        self.status.plan_fallbacks.clear(agent);
        lock(&self.registry).set_plan_limit_fallback(agent, None)
    }
}

/// Show what `notice` says of an agent's calls in its chat, `ui`, and,
/// given the hub and the agent, on its rows, once each time it changes
/// them. Without them, only the status line says it.
pub(crate) async fn show_plan_fallback(
    rows: Option<(&AgentHub, AgentId)>,
    ui: &AgentUi,
    notice: &PlanFallbackNotice,
) {
    let now = aura_core_types::time::now_ms() / 1000;
    let text = notice.chat_text(now);
    let Some((hub, agent)) = rows else {
        ui.send(aura_ui::UiCommand::SetStatus(text)).await;
        return;
    };
    if !hub.status.plan_fallbacks.note(agent, notice) {
        return;
    }
    tracing::info!(%agent, twin = %notice.twin, restored = notice.restored, "Plan-limit fallback");
    let command = if notice.restored {
        crate::event_loop::handlers::system_message(text)
    } else {
        aura_ui::UiCommand::ShowWarning(text)
    };
    ui.send(command).await;
    hub.send_agent_list().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(until: u64, restored: bool) -> PlanFallbackNotice {
        PlanFallbackNotice {
            model: "claude/claude-opus-4-7".to_string(),
            twin: "aura-claude-opus-4-7".to_string(),
            until,
            restored,
        }
    }

    #[test]
    fn an_agents_own_choice_wins_over_the_default() {
        let fallbacks = PlanFallbacks::new(PlanLimitFallback::Off);
        let (a, b) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
        assert_eq!(fallbacks.of(a), PlanLimitFallback::Off);
        assert!(!fallbacks.is_chosen(a));
        fallbacks.choose(a, PlanLimitFallback::Zos);
        assert_eq!(fallbacks.of(a), PlanLimitFallback::Zos);
        assert!(fallbacks.is_chosen(a));
        assert_eq!(fallbacks.of(b), PlanLimitFallback::Off);
    }

    #[test]
    fn a_cleared_choice_follows_the_default_again() {
        let fallbacks = PlanFallbacks::new(PlanLimitFallback::Zos);
        let agent = AgentId::new([1; 32]);
        fallbacks.choose(agent, PlanLimitFallback::Off);
        fallbacks.clear(agent);
        assert_eq!(fallbacks.of(agent), PlanLimitFallback::Zos);
        assert!(!fallbacks.is_chosen(agent));
        fallbacks.clear(agent);
        assert!(!fallbacks.is_chosen(agent), "clearing twice is harmless");
    }

    #[test]
    fn a_restored_choice_wins_over_the_default_off_too() {
        let fallbacks = PlanFallbacks::new(PlanLimitFallback::Zos);
        let (off, on, never) = (
            AgentId::new([1; 32]),
            AgentId::new([2; 32]),
            AgentId::new([3; 32]),
        );
        fallbacks.restore(vec![
            (off, PlanLimitFallback::Off),
            (on, PlanLimitFallback::Zos),
        ]);
        assert_eq!(fallbacks.of(off), PlanLimitFallback::Off);
        assert!(fallbacks.is_chosen(off));
        assert_eq!(fallbacks.of(on), PlanLimitFallback::Zos);
        assert_eq!(fallbacks.of(never), PlanLimitFallback::Zos, "the default");
        assert!(!fallbacks.is_chosen(never));
    }

    #[test]
    fn a_row_says_so_until_the_reset_or_the_plan_is_back() {
        let fallbacks = PlanFallbacks::new(PlanLimitFallback::Zos);
        let agent = AgentId::new([1; 32]);
        assert!(
            fallbacks.note(agent, &notice(100, false)),
            "the row changes"
        );
        assert!(!fallbacks.note(agent, &notice(100, false)), "said once");
        assert_eq!(fallbacks.row_text(agent, 99).as_deref(), Some(ROW_TEXT));
        assert_eq!(fallbacks.row_text(agent, 100), None, "past the reset");
        assert!(fallbacks.note(agent, &notice(200, false)));
        assert!(
            fallbacks.note(agent, &notice(200, true)),
            "back on the plan"
        );
        assert_eq!(fallbacks.row_text(agent, 150), None);
        assert!(!fallbacks.note(agent, &notice(200, true)));
    }
}
