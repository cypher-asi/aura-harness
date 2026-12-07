//! A cloud connection reports what actually happened to its node.

use super::*;
use aura_engine_cloud::{BootStage, StageState};

impl TurnChat<'_> {
    /// Show a boot step of the machine in a console, which says
    /// "Waking cloud machine" when the steps begin with a wake and
    /// "Reconnecting…" when the machine is already up and only its node
    /// is claimed again (a turn picked up after a restart).
    pub(super) async fn show_boot(&mut self, event: BootEvent) {
        if self.waking.is_none() {
            self.update_deferred = false;
            self.reconnect = !wakes(&event);
            let (kind, row_title) = console_kind(&event);
            let console = BootConsoleUi::new(self.ui.clone(), kind).cause("turn");
            self.waking = Some(match &self.rows {
                Some((hub, agent)) => console.tracking_steps(Arc::clone(hub), *agent, row_title),
                None => console,
            });
        }
        if matches!(&event, BootEvent::Stage { stage: BootStage::InstallBuild, state: StageState::Skipped(why) } if !why.contains("hub's build already"))
        {
            self.update_deferred = true;
        }
        if let Some(console) = &self.waking {
            console.show(vec![event]).await;
        }
    }

    /// The turn's first event ends the wake's console.
    pub(super) async fn end_wake(&mut self, event: &RemoteEvent) {
        let Some(console) = self.waking.take() else {
            return;
        };
        match event {
            RemoteEvent::Failed(_) if self.cancel.is_cancelled() => {
                console
                    .end(
                        false,
                        "Stop requested; its machine has not confirmed the stop.".to_string(),
                    )
                    .await;
            }
            RemoteEvent::Failed(err) if self.reconnect => {
                console
                    .end(false, format!("Could not reconnect to the machine: {err}"))
                    .await;
            }
            RemoteEvent::Failed(err) => {
                console
                    .end(false, format!("Could not wake the machine: {err}"))
                    .await;
            }
            _ if self.update_deferred => {
                console.end(true, "Connected to the existing build; node update deferred until the turn ends.".into()).await;
            }
            RemoteEvent::Status(status) if status.starts_with(crate::cloud::hub::WAITING) => {
                console
                    .end(
                        true,
                        "Connected; waiting for the turn already running on the machine.".into(),
                    )
                    .await;
            }
            _ if self.reconnect => {
                console
                    .end(true, "Reconnected; its turn runs on.".to_string())
                    .await;
            }
            _ => {
                console
                    .end(true, "Awake; the turn runs on it.".to_string())
                    .await;
            }
        }
    }
}
