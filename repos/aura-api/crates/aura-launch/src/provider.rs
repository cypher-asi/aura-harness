//! [`Provider`]: everything outside the launch record the server phases
//! call: boxd, the node on the machine, plan secrets and recovery. aura-api
//! implements it over its boxd client; `crate::fake::FakeProvider` in
//! tests.
//!
//! The trait speaks in launch terms (start the node, claim it), so the
//! shell scripts and secret naming stay in aura-api and the phases stay
//! pure logic.

use crate::record::Snapshot;
use crate::wire::messages::{ProviderOp, ProviderStatus};
use crate::wire::{MaskedTail, NodeToken, PlanAccess};
use async_trait::async_trait;
use std::collections::BTreeMap;

/// The label every launch's machine carries its generation in. Name alone
/// never authorizes a mutation: this label must match.
pub const GENERATION: &str = "aura.generation";

/// A provider machine, as `get` sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vm {
    pub name: String,
    /// The immutable instance id; a machine re-made under the name has
    /// another.
    pub instance: String,
    pub labels: BTreeMap<String, String>,
    pub status: VmStatus,
    /// The attested domain, empty until the provider assigns it.
    pub domain: String,
}

impl Vm {
    /// Whether the machine carries `generation`.
    #[must_use]
    pub fn is_generation(&self, generation: &str) -> bool {
        self.labels.get(GENERATION).map(String::as_str) == Some(generation)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmStatus {
    Running,
    Starting,
    Stopped,
    Other,
}

/// A machine to make from a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmSpec {
    pub name: String,
    pub size: &'static str,
    pub labels: BTreeMap<String, String>,
    pub snapshot: Snapshot,
}

/// A provider call that failed. Never carries the provider's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{} failed: {fault:?}", op.as_str())]
pub struct ProviderError {
    pub op: ProviderOp,
    pub fault: Fault,
}

/// How a provider call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Refused with this status; nothing changed.
    Refused(ProviderStatus),
    /// No answer within this many seconds: it may or may not have taken
    /// effect.
    Timeout { seconds: u32 },
    /// The connection failed: it may or may not have taken effect.
    Unreachable,
}

impl ProviderError {
    #[must_use]
    pub const fn new(op: ProviderOp, fault: Fault) -> Self {
        Self { op, fault }
    }

    /// Whether the outcome is unknown and the call worth another try.
    #[must_use]
    pub const fn is_unanswered(&self) -> bool {
        matches!(self.fault, Fault::Timeout { .. } | Fault::Unreachable)
    }
}

/// How starting the node went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeStart {
    /// 0 on success; `None` when it did not finish.
    pub exit_code: Option<i32>,
    /// The binary's digest differed from the pinned release.
    pub release_mismatch: bool,
    /// The last lines of the node's log, masked.
    pub log: MaskedTail,
}

/// What the node is told at `claim`.
#[derive(Debug, Clone)]
pub struct NodeClaim {
    pub node_id: String,
    pub node_token: NodeToken,
    /// Server-generated, 64 hex.
    pub mesh_token: String,
    pub owner: String,
    pub public_url: String,
    pub plans: Vec<serde_json::Value>,
}

/// The node's answer to its claim, parsed by the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeAnswer {
    pub node_id: String,
    pub build: String,
    pub port: u16,
    pub protocol: u32,
    pub sealed: u64,
    /// Passed to the client as named: short identifiers, checked by
    /// `claim` before they are kept.
    pub tools: Vec<String>,
    pub features: Vec<String>,
}

/// A launch's machine, for recovery enrollment. `node_token` comes from
/// the request and is never recorded; the broker binds the enrollment to
/// its hash.
#[derive(Debug, Clone)]
pub struct Enrollment {
    pub machine: String,
    pub generation: String,
    pub instance: String,
    pub member: String,
    pub install: String,
    pub node_token: NodeToken,
}

/// The calls launch makes outside its record. Every mutating call names
/// the instance recorded at `create`; the phases check its generation
/// first. Implementations bound nothing in time: the phases time each call.
#[async_trait]
pub trait Provider: Send + Sync {
    /// The machine called `name`, if the API's key sees one.
    async fn get(&self, name: &str) -> Result<Option<Vm>, ProviderError>;
    /// Whether the snapshot can start machines.
    async fn snapshot_ready(&self, snapshot: &Snapshot) -> Result<bool, ProviderError>;
    /// Make a machine. A lost reply may have made it: the phases `get`
    /// before another create.
    async fn create(&self, spec: &VmSpec) -> Result<Vm, ProviderError>;
    /// Whether the node answers `/health` on the machine.
    async fn node_health(&self, instance: &str) -> Result<bool, ProviderError>;
    /// An existing launch may predate service supervision. Require its
    /// working node and claim socket, without starting or upgrading it.
    async fn claim_ready(&self, instance: &str) -> Result<bool, ProviderError> {
        self.node_health(instance).await
    }
    /// Start the node, checking its binary is `sha256`.
    async fn start_node(&self, instance: &str, sha256: &str) -> Result<NodeStart, ProviderError>;
    /// The labels binding `plan` to `generation`, or `None` when the plan's
    /// access is not well formed.
    fn plan_labels(&self, generation: &str, plan: &PlanAccess) -> Option<BTreeMap<String, String>>;
    /// The labels that make the machine of `generation` for `member`
    /// enrollable for recovery, or none when the tenant and member are not
    /// configured for it (`docs/managed-node-broker.md`).
    fn recovery_labels(&self, generation: &str, member: &str) -> BTreeMap<String, String>;
    /// Register the plan's secret and attach it; returns its claim template.
    async fn attach_plan(
        &self,
        instance: &str,
        generation: &str,
        plan: &PlanAccess,
    ) -> Result<serde_json::Value, ProviderError>;
    /// Remove the plan secret of `generation`; absent is success.
    async fn remove_plan(
        &self,
        generation: &str,
        plan: crate::wire::PlanChoice,
    ) -> Result<(), ProviderError>;
    /// Claim the node. `None`: its answer could not be read.
    async fn claim(
        &self,
        instance: &str,
        claim: &NodeClaim,
    ) -> Result<Option<NodeAnswer>, ProviderError>;
    async fn pin_port(&self, instance: &str) -> Result<(), ProviderError>;
    async fn disable_challenge(&self, instance: &str) -> Result<(), ProviderError>;
    async fn retain(&self, instance: &str) -> Result<(), ProviderError>;
    /// Enroll the machine for recovery when the tenant and member are
    /// configured for it; nothing to do is success. Re-running attaches once.
    async fn enroll_recovery(&self, enrollment: &Enrollment) -> Result<(), ProviderError>;
    /// Put the instance to sleep; one already asleep is success.
    async fn hibernate(&self, instance: &str) -> Result<(), ProviderError>;
    /// Wake the instance; one already running is success.
    async fn start(&self, instance: &str) -> Result<(), ProviderError>;
    /// Destroy the instance; an absent one is success.
    async fn destroy(&self, instance: &str) -> Result<(), ProviderError>;
}
