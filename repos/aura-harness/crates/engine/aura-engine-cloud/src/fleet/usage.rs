//! Metered usage of the machines.

use crate::provider::{MachineInfo, UsageReading, VmProvider};
use aura_core_types::{VmEvent, VmPayload};
use std::time::Duration;

use super::{VmFleet, VmLedger};

impl VmFleet {
    /// Read every machine's meter and write a `usage` row for each.
    pub async fn record_usage(&self) {
        if *self.usage_denied.lock() {
            return;
        }
        let targets: Vec<(String, MachineInfo, String)> = self
            .machines
            .lock()
            .iter()
            .map(|(agent, e)| (agent.clone(), e.machine.clone(), e.ledger.clone()))
            .collect();
        for (agent, machine, ledger) in targets {
            match self.provider.machine_usage(&machine.id).await {
                Ok(reading) => {
                    self.row(
                        &ledger,
                        &VmPayload {
                            usage: Some(reading.usage),
                            currency: Some(reading.currency.clone()),
                            ..Self::base_row(VmEvent::Usage, &machine)
                        },
                    );
                    if let Some(entry) = self.machines.lock().get_mut(&agent) {
                        entry.usage = Some(reading);
                    }
                }
                Err(err) if err.is_permission_denied() => {
                    tracing::info!("boxd usage needs an org admin key; costs are estimated");
                    *self.usage_denied.lock() = true;
                    return;
                }
                Err(err) => {
                    tracing::debug!(machine = %machine.name, error = %err, "usage read failed");
                }
            }
        }
    }

    /// Write `agent`'s machine's running total, `reading`, as an
    /// `accrued` row on its ledger, which a later hub starts from.
    pub fn record_accrued(&self, agent: &str, reading: UsageReading) {
        let found = (self.machines.lock().get(agent))
            .map(|entry| (entry.machine.clone(), entry.ledger.clone()));
        let Some((machine, ledger)) = found else {
            return;
        };
        self.row(
            &ledger,
            &VmPayload {
                usage: Some(reading.usage),
                currency: Some(reading.currency),
                ..Self::base_row(VmEvent::Accrued, &machine)
            },
        );
    }

    /// Whether boxd refused usage calls.
    #[must_use]
    pub fn usage_denied(&self) -> bool {
        *self.usage_denied.lock()
    }

    /// After a destroy, read the machine's meter until boxd marks it
    /// complete (or `attempts` run out, `every` apart) and record the
    /// final figure on `ledger`.
    pub async fn settle_usage(
        &self,
        machine_id: &str,
        name: &str,
        ledger: &str,
        attempts: u32,
        every: Duration,
    ) {
        if self.usage_denied() {
            return;
        }
        settle_usage(
            self.provider.as_ref(),
            self.ledger.as_ref(),
            machine_id,
            name,
            ledger,
            attempts,
            every,
        )
        .await;
    }

    /// Preserve the final metering pass without delaying a verified archive.
    pub(super) fn settle_archived_usage(&self, id: String, name: String, ledger: String) {
        if self.usage_denied() {
            return;
        }
        let provider = self.provider();
        let writer = self.ledger.clone();
        tokio::spawn(async move {
            settle_usage(
                provider.as_ref(),
                writer.as_ref(),
                &id,
                &name,
                &ledger,
                6,
                Duration::from_secs(300),
            )
            .await;
        });
    }
}

async fn settle_usage(
    provider: &dyn VmProvider,
    writer: &dyn VmLedger,
    machine_id: &str,
    name: &str,
    ledger: &str,
    attempts: u32,
    every: Duration,
) {
    for attempt in 0..attempts.max(1) {
        if attempt > 0 {
            tokio::time::sleep(every).await;
        }
        match provider.machine_usage(machine_id).await {
            Ok(reading) if reading.usage.complete => {
                writer.record(
                    ledger,
                    &VmPayload {
                        usage: Some(reading.usage),
                        currency: Some(reading.currency),
                        reason: Some("final".into()),
                        ..VmPayload::new(VmEvent::Usage, machine_id, name)
                    },
                );
                return;
            }
            Ok(_) => {}
            Err(err) if err.is_permission_denied() => return,
            Err(err) => {
                tracing::debug!(machine = %name, error = %err, "final usage read failed");
            }
        }
    }
}
