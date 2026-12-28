//! A click during startup joins the same connection as saved work. The
//! event loop keeps accepting input until that connection is installed.

use super::*;
use aura_core_auth::Owner;
use aura_engine_cloud::boot::BootStep;

pub(in crate::event_loop::cloud) struct PendingMove {
    agent: AgentId,
    owner: Owner,
    archive_at_click: Option<i64>,
    activation: Option<HubSwitch>,
    console: BootConsoleUi,
    mark: MoveMark,
    step: BootStep,
    updates: boot::Updates,
}

impl PendingMove {
    pub(super) async fn queue(
        state: &mut LoopState<'_>,
        agent: AgentId,
        console: BootConsoleUi,
        mark: MoveMark,
        activation: Option<HubSwitch>,
    ) {
        let owner = owners::current(state);
        let archive_at_click = archives::recorded_generation(&state.hub, agent);
        let (boot, updates) = console.listen().await;
        let step = boot.step(BootStage::Connect);
        step.waiting("Reconnecting cloud machines", None);
        let start = match connection::zid_refusal(state) {
            Some(why) => Err(why.to_string()),
            None => connection::begin_reported(state, boot).await,
        };
        if let Err(why) = start {
            step.fail(why.clone());
            updates.drain().await;
            console.end(false, why).await;
            return;
        }
        state.cloud.pending_moves.push(Self {
            agent,
            owner,
            archive_at_click,
            activation,
            console,
            mark,
            step,
            updates,
        });
    }

    pub(in crate::event_loop::cloud) async fn resume(
        self,
        state: &mut LoopState<'_>,
        hub: Option<&Arc<CloudHub>>,
    ) {
        let agent = self.agent;
        let ready = hub
            .ok_or_else(|| "Cloud reconnection failed. Retry the move.".to_string())
            .and_then(|hub| {
                // Reconnection can reveal a remote turn, a different
                // machine root or an owner that was unknown at click time.
                if owners::current(state) != self.owner {
                    return Err("The signed-in account changed. Retry the move.".into());
                }
                if let Some(why) = connection::zid_refusal(state) {
                    return Err(why.into());
                }
                if let Some(why) = foreign_owner(state, hub, agent) {
                    return Err(why);
                }
                if let Some(root) = hub.machine_root(agent) {
                    return Err(spawned_on_machine(state, agent, root));
                }
                if state.hub.is_running(agent) || state.cloud.is_running(agent) {
                    return Err(
                        "This agent is working. Wait for its turn to finish before moving it."
                            .into(),
                    );
                }
                // A later archive supersedes the click, even for a coordinator.
                if archives::recorded_generation(&state.hub, agent)
                    .is_some_and(|at| Some(at) != self.archive_at_click)
                {
                    return Err("The agent was archived while reconnecting. Move cancelled.".into());
                }
                Ok(Arc::clone(hub))
            });
        match ready {
            Ok(hub) => {
                self.step.finish();
                self.updates.drain().await;
                move_to_cloud(state, hub, agent, self.console, self.mark, self.activation).await;
            }
            Err(why) => {
                self.step.fail(why.clone());
                self.updates.drain().await;
                self.console.end(false, why).await;
            }
        }
    }
}
