//! Setting a new agent machine up, as the [`BootStage::Configure`] stage:
//! each setting is shown, and none is fatal.

use crate::boot::{BootReporter, BootStage};
use crate::boxd::CALL_TIMEOUT;
use crate::error::{CloudError, CloudResult};
use crate::machine_env::NODE_PORT;
use crate::provider::MachineInfo;

use super::{VmFleet, AUTO_HIBERNATE_BACKSTOP_SECS};

impl VmFleet {
    /// Set `agent`'s new machine up as the [`BootStage::Configure`]
    /// stage: bot protection off, its domain pinned to its node
    /// ([`Self::pin_agent_domain`]), boxd's hibernation backstop on and the
    /// idle settings of [`Self::run_alone`], each shown and never fatal.
    pub(super) async fn configure(
        &self,
        agent: &str,
        machine: &MachineInfo,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        boot.run(BootStage::Configure, async {
            self.bot_protection_off(machine, boot).await;
            self.domain_on_node(agent, machine, boot).await;
            self.hibernation_backstop(machine, boot).await;
            self.keep_working_alone(agent, machine, boot).await;
            Ok::<_, CloudError>(())
        })
        .await
    }

    async fn domain_on_node(&self, agent: &str, machine: &MachineInfo, boot: &BootReporter) {
        let pinned = boot
            .wait(
                BootStage::Configure,
                format!("boxd is pinning its domain to the node's port {NODE_PORT}"),
                Some(CALL_TIMEOUT * 2),
                self.pin_agent_domain(agent, &machine.name),
            )
            .await;
        match pinned {
            Ok(_) => boot.log(
                BootStage::Configure,
                false,
                format!(
                    "its domain stays on the node's port {NODE_PORT}, whatever else listens there"
                ),
            ),
            Err(err) => {
                tracing::warn!(machine = %machine.name, error = %err, "could not pin the machine's domain to its node");
                boot.log(
                    BootStage::Configure,
                    true,
                    format!(
                        "a server started there may take its domain until its next claim: {err}"
                    ),
                );
            }
        }
    }

    async fn keep_working_alone(&self, agent: &str, machine: &MachineInfo, boot: &BootReporter) {
        let set = boot
            .wait(
                BootStage::Configure,
                "boxd is setting it to keep working while this computer is away",
                Some(CALL_TIMEOUT),
                self.run_alone(&machine.name),
            )
            .await;
        match set {
            Ok(()) => {
                self.note_run_alone(agent);
                boot.log(
                    BootStage::Configure,
                    false,
                    "it keeps working while this computer is away",
                );
            }
            Err(err) => {
                tracing::warn!(machine = %machine.name, error = %err, "could not set the machine to keep working while the hub is away");
                boot.log(
                    BootStage::Configure,
                    true,
                    format!("it may pause while this computer is away: {err}"),
                );
            }
        }
    }

    async fn bot_protection_off(&self, machine: &MachineInfo, boot: &BootReporter) {
        // boxd's bot check would answer API calls with a 503.
        let bot = boot
            .wait(
                BootStage::Configure,
                "boxd is turning bot protection off",
                Some(CALL_TIMEOUT),
                self.provider.set_bot_protection(&machine.name, false),
            )
            .await;
        if let Err(err) = bot {
            tracing::warn!(machine = %machine.name, error = %err, "could not turn bot protection off");
            boot.log(
                BootStage::Configure,
                true,
                format!("bot protection stays on: {err}"),
            );
        } else {
            boot.log(
                BootStage::Configure,
                false,
                "bot protection off for the node API",
            );
        }
    }

    async fn hibernation_backstop(&self, machine: &MachineInfo, boot: &BootReporter) {
        match boot
            .wait(
                BootStage::Configure,
                "boxd is setting the hibernation backstop",
                Some(CALL_TIMEOUT),
                self.provider
                    .set_auto_hibernate(&machine.name, AUTO_HIBERNATE_BACKSTOP_SECS),
            )
            .await
        {
            Ok(()) => boot.log(
                BootStage::Configure,
                false,
                format!(
                    "boxd hibernates it after {} min idle",
                    AUTO_HIBERNATE_BACKSTOP_SECS / 60
                ),
            ),
            Err(err) => {
                tracing::warn!(machine = %machine.name, error = %err, "could not set the hibernation backstop");
                boot.log(
                    BootStage::Configure,
                    true,
                    format!("no hibernation backstop: {err}"),
                );
            }
        }
    }
}
