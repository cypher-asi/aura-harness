//! A managed start runs through `/v1/cloud/launches` (`launch/`), the only
//! launch path since B9: the old `/v1/cloud/vms` select and bootstrap
//! answer 410 `UPDATE_APP`. The slot checks here bound where a launch's
//! node token, plan and cancellation may go.

use aura_config::BoxdToken;

use super::{CloudResult, MachineInfo, ManagedBootstrap, ManagedProvider};
use crate::provider::BootstrappedAgent;
use crate::CloudError;

pub(super) const GENERATION: &str = "aura.generation";

// Match the API's slot-qualified DNS name, and reject IP literals and hosts
// the HTTP URL parser rewrites rather than connecting to the attested name.
pub(super) fn is_slot_domain(domain: &str, name: &str) -> bool {
    domain.len() <= 253
        && domain
            .split_once('.')
            .is_some_and(|(first, _)| first == name)
        && domain.split('.').all(is_dns_label)
        && reqwest::Url::parse(&format!("https://{domain}"))
            .is_ok_and(|url| url.domain() == Some(domain))
}

fn is_dns_label(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[async_trait::async_trait]
impl ManagedBootstrap for ManagedProvider {
    async fn cancel(&self, machine: &MachineInfo) -> CloudResult<()> {
        match self.cancel_launched(machine).await {
            Some(cancelled) => cancelled,
            // Only a launch this run started can be cancelled: the old
            // generation cancel is retired, and a name alone must never
            // release a machine.
            None => Err(CloudError::BadState {
                machine: machine.name.clone(),
                state: "not launched by this app in this run".into(),
                op: "cancel",
            }),
        }
    }

    async fn ready(&self, machine: &MachineInfo) -> CloudResult<()> {
        // The machine runs the release commit; the workspace commit moves
        // here when sync joins the launch driver (README, B9).
        let commit = machine
            .labels
            .get("aura.commit")
            .cloned()
            .unwrap_or_default();
        self.launch_ready(machine, &commit).await
    }

    async fn gateway_token(&self, machine: &MachineInfo) -> CloudResult<BoxdToken> {
        self.gateway(machine).await
    }

    async fn bootstrap(
        &self,
        name: &str,
        agent: &str,
        owner: &str,
        install: &str,
        model: Option<&str>,
    ) -> CloudResult<BootstrappedAgent> {
        let plan = model.map(super::model::plan_for).transpose()?.flatten();
        self.require_launches().await?;
        self.bootstrap_launch(name, agent, owner, install, plan)
            .await
    }
}

impl ManagedProvider {
    /// The server phases through `/v1/cloud/launches`. The plan's access is
    /// sent with each advance and never recorded.
    async fn bootstrap_launch(
        &self,
        name: &str,
        agent: &str,
        owner: &str,
        install: &str,
        plan: Option<aura_core_auth::ProviderKind>,
    ) -> CloudResult<BootstrappedAgent> {
        let (access, grant) = match plan {
            Some(kind) => {
                let grant = self.plan(name, kind).await?;
                let access =
                    serde_json::from_value(grant.clone()).map_err(|_| super::invalid("plan"))?;
                (Some(access), Some(grant))
            }
            None => (None, None),
        };
        let slot = self.launch(name, agent, owner, install, access).await?;
        if let Some(grant) = grant {
            // `launch` checked the receipt, which requires a generation.
            if let Some(generation) = slot.machine.labels.get(GENERATION) {
                *self.published_plan.lock() = Some(super::model::fingerprint(generation, &grant));
            }
        }
        Ok(slot)
    }
}

// The server selects capacity. It cannot redirect a plan, node token or
// cancellation outside the authenticated owner's canonical slot namespace.
pub(super) fn account_slot(base: &str, selected: &str) -> bool {
    selected == base
        || selected
            .strip_prefix(base)
            .and_then(|suffix| suffix.strip_prefix('-'))
            .is_some_and(|n| {
                n.parse::<u8>()
                    .is_ok_and(|ordinal| (1..=63).contains(&ordinal) && ordinal.to_string() == n)
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbered_extra_slots_of_the_base_belong_to_the_account() {
        for (selected, belongs) in [
            ("one", true),
            ("one-2", true),
            ("one-63", true),
            ("one-0", false),
            ("one-02", false),
            ("one-64", false),
            ("two-1", false),
            ("one-1-2", false),
        ] {
            assert_eq!(account_slot("one", selected), belongs, "{selected}");
        }
    }

    #[test]
    fn a_slot_domain_is_the_slot_name_under_a_plain_dns_name() {
        for (domain, ok) in [
            ("one.fleet.example.invalid", true),
            ("one..invalid", false),
            ("one.", false),
            ("one.example/path", false),
            ("one.example:80", false),
            ("http://one.example", false),
            ("one.boxd.sh@attacker.invalid", false),
            ("other.boxd.sh", false),
        ] {
            assert_eq!(is_slot_domain(domain, "one"), ok, "{domain}");
        }
    }
}
