//! A receipt authorizes sending a node bearer only to the requested slot's
//! API-attested domain. Never retry a one-shot allocation on decode failure.

use aura_config::BoxdToken;
use aura_core_protocol::cloud::{NodeClaimed, NODE_PROTOCOL};

use super::{
    invalid, CloudResult, Fleet, MachineInfo, ManagedBootstrap, ManagedProvider, Slot, Status,
};
use crate::build_cache::{is_build_id, is_sha256};
use crate::machine_env::NODE_PORT;
use crate::names::{LABEL_AGENT, LABEL_OWNER, LABEL_ROLE, ROLE_AGENT};
use crate::provider::BootstrappedAgent;
use crate::CloudError;

#[derive(serde::Deserialize)]
struct Receipt {
    machines: [Slot; 1],
    build: String,
    claimed: NodeClaimed,
    node_token: String,
}

const GENERATION: &str = "aura.generation";

impl Receipt {
    fn validate(self, name: &str, agent: &str, owner: &str) -> CloudResult<BootstrappedAgent> {
        let [slot] = self.machines;
        let node_token = BoxdToken::new(self.node_token);
        let labels = [
            (LABEL_AGENT, agent),
            (LABEL_OWNER, owner),
            (LABEL_ROLE, ROLE_AGENT),
        ];
        if slot.name != name
            || slot
                .labels
                .get("aura.recovery")
                .is_some_and(|digest| !is_sha256(digest) || !is_sha256(agent))
            || !matches!(slot.status, Status::Running)
            || !is_slot_domain(&slot.domain, name)
            || !slot
                .labels
                .get("aura.release")
                .is_some_and(|sha| is_sha256(sha))
            || !labels.iter().all(|&(key, value)| {
                !value.is_empty() && slot.labels.get(key).map(String::as_str) == Some(value)
            })
            || !is_build_id(&self.build)
            || self.claimed.build.as_deref() != Some(&self.build)
            || self.claimed.node_id != name
            || self.claimed.port != NODE_PORT
            || self.claimed.protocol != NODE_PROTOCOL
            || self.claimed.sealed != 0
            || node_token.expose().len() != 64
            || !node_token
                .expose()
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(unverified_receipt());
        }
        Ok(BootstrappedAgent {
            machine: slot.into(),
            node_token,
            claimed: self.claimed,
        })
    }
}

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

#[derive(serde::Deserialize)]
struct Selection {
    name: String,
    build: String,
    commit: String,
    sha256: String,
}

#[async_trait::async_trait]
impl ManagedBootstrap for ManagedProvider {
    async fn cancel(&self, machine: &MachineInfo) -> CloudResult<()> {
        if let Some(cancelled) = self.cancel_launched(machine).await {
            return cancelled;
        }
        let generation = machine
            .labels
            .get(GENERATION)
            .filter(|value| is_sha256(value))
            .ok_or_else(|| invalid("cancel"))?;
        let body =
            serde_json::json!({"action": "cancel", "name": machine.name, "generation": generation});
        let fleet: Fleet = self.request("cancel", &body).await?;
        if !fleet.machines.is_empty() {
            return Err(invalid("cancel"));
        }
        Ok(())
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
        if self.uses_launches().await {
            return self
                .bootstrap_launch(name, agent, owner, install, plan)
                .await;
        }
        self.bootstrap_vms(name, agent, owner, install, plan).await
    }
}

impl ManagedProvider {
    /// The old path: select, then bootstrap through `/v1/cloud/vms`.
    async fn bootstrap_vms(
        &self,
        name: &str,
        agent: &str,
        owner: &str,
        install: &str,
        plan: Option<aura_core_auth::ProviderKind>,
    ) -> CloudResult<BootstrappedAgent> {
        // Pin the answer across the two requests: a promotion in between
        // must never silently substitute a different executable.
        tracing::info!(operation = "select", "selecting managed release");
        let pin: Selection = self
            .request(
                "select",
                &serde_json::json!({"action":"select","agent":agent}),
            )
            .await
            .map_err(selection_error)?;
        if !account_slot(name, &pin.name)
            || !is_build_id(&pin.build)
            || !is_sha256(&pin.sha256)
            || pin.commit.len() != 40
            || !pin.commit.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid("select"));
        }
        let name = pin.name.as_str();
        tracing::info!(
            operation = "bootstrap",
            "selected release; requesting managed slot"
        );
        let mut body = serde_json::json!({
            "action": "bootstrap", "name": name, "agent": agent,
            "owner": owner, "install": install, "sha256": pin.sha256,
        });
        if let Some(kind) = plan {
            body["plan"] = self.plan(name, kind).await?;
        }
        let receipt = self.request_slot(&body).await?;
        tracing::info!(operation = "receipt", "validating managed slot");
        let labels = &receipt.machines[0].labels;
        if receipt.build != pin.build
            || !labels.get(GENERATION).is_some_and(|value| is_sha256(value))
            || labels.get("aura.release") != Some(&pin.sha256)
            || labels.get("aura.commit") != Some(&pin.commit)
            || labels.get("aura.install").map(String::as_str) != Some(install)
        {
            return Err(unverified_receipt());
        }
        let slot = receipt.validate(name, agent, owner)?;
        if let Some(grant) = body.get("plan") {
            let generation = &slot.machine.labels[GENERATION];
            *self.published_plan.lock() = Some(super::model::fingerprint(generation, grant));
        }
        Ok(slot)
    }
}

impl ManagedProvider {
    /// The new path: the server phases through `/v1/cloud/launches`. The
    /// plan's access is sent with each advance and never recorded.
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
                let access = serde_json::from_value(grant.clone()).map_err(|_| invalid("plan"))?;
                (Some(access), Some(grant))
            }
            None => (None, None),
        };
        let slot = self.launch(name, agent, owner, install, access).await?;
        if let Some(grant) = grant {
            let generation = &slot.machine.labels[GENERATION];
            *self.published_plan.lock() = Some(super::model::fingerprint(generation, &grant));
        }
        Ok(slot)
    }
}

fn selection_error(err: CloudError) -> CloudError {
    let reason = match err {
        CloudError::Timeout { after, .. } => format!("timed out after {after:?}"),
        CloudError::Transport { .. } => "service unreachable".into(),
        CloudError::Rpc { code, .. } if code == "Unavailable" => "HTTP 503".into(),
        other => return other,
    };
    CloudError::SelectionUnavailable(reason)
}

fn unverified_receipt() -> CloudError {
    CloudError::UnconfirmedBootstrap("returned an invalid or mismatched slot receipt".into())
}

// A dropped connection or invalid response is not proof that allocation failed.
fn bootstrap_error(err: CloudError) -> CloudError {
    let reason = match err {
        CloudError::Timeout { after, .. } => format!("timed out after {after:?}"),
        CloudError::Transport { .. } => "lost contact with the service".into(),
        CloudError::Rpc { code, .. } if code == "Unavailable" => "returned HTTP 503".into(),
        CloudError::Rpc { code, .. } => format!("returned HTTP {code}"),
        CloudError::InvalidResponse { .. } => return unverified_receipt(),
        other => return other,
    };
    CloudError::UnconfirmedBootstrap(reason)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Diagnosis {
    comparison: Comparison,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Comparison {
    Match,
    Mismatch,
    Unknown,
}

impl ManagedProvider {
    async fn request_slot(&self, body: &serde_json::Value) -> CloudResult<Receipt> {
        match self.request("bootstrap", body).await {
            Err(CloudError::SlotOccupied(_)) => Err(self.occupied().await),
            result => result.map_err(bootstrap_error),
        }
    }

    // Always return an error, even when the original assignment is intact.
    pub(crate) async fn occupied(&self) -> CloudError {
        let result: CloudResult<Diagnosis> = self
            .request("diagnose", &serde_json::json!({"action":"diagnose"}))
            .await;
        CloudError::SlotOccupied(std::borrow::Cow::Borrowed(match result.map(|d| d.comparison) {
            Ok(Comparison::Match) => "The account VM matches its original assignment. Check that assignment in the original hub.",
            Ok(Comparison::Mismatch) => "VM identity or assignment conflicts with the reservation. Contact support for reconciliation.",
            _ => "The original assignment could not be verified. Contact support for reconciliation.",
        }))
    }
}

// The server selects capacity. It cannot redirect a plan, node token or
// cancellation outside the authenticated owner's canonical slot namespace.
// A user has no fixed number of slots: any ordinal the API's `smallint`
// column holds (1 to 32767) is canonical.
pub(crate) fn account_slot(base: &str, selected: &str) -> bool {
    selected == base
        || selected
            .strip_prefix(base)
            .and_then(|suffix| suffix.strip_prefix('-'))
            .is_some_and(|n| {
                n.parse::<i16>()
                    .is_ok_and(|ordinal| ordinal >= 1 && ordinal.to_string() == n)
            })
}
