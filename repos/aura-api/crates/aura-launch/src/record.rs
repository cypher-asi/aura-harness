//! The launch record: what [`crate::store::LaunchStore`] keeps per launch
//! (`docs/cloud-boot/phases.md`, "The launch record").
//!
//! `phase` is the phase to run next while the launch is under way, and the
//! last one run once it has stopped (`ready_server`, `ready`, `failed`).
//! Everything a phase learns is kept in [`Body`], so a phase re-run after
//! a lost reply or a killed request finds what its earlier run did.

use crate::wire::{
    CleanupState, LaunchFailure, LaunchState, LaunchView, MachineStatus, MachineView,
    NodeTokenHash, NodeView, Phase, PlanChoice,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The release a launch pins at `reserve` and uses throughout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// The build id (16 hex).
    pub build: String,
    /// The commit it was built from (40 hex).
    pub commit: String,
    /// The binary's sha256 (64 hex).
    pub sha256: String,
    /// The provider snapshot new machines start from.
    pub snapshot: Snapshot,
}

/// A provider snapshot, by immutable id and the version it must still be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub name: String,
    pub version: u64,
}

/// One launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub id: Uuid,
    /// The client's idempotency key.
    pub key: String,
    /// The agent's 64-hex id.
    pub member: String,
    pub install: String,
    pub ordinal: u16,
    /// The provider name, `aura-vm-<owner>` or `aura-vm-<owner>-<ordinal>`.
    pub machine: String,
    /// 64 hex; the `aura.generation` label and the `account_vms` row's.
    pub generation: String,
    pub node_token_hash: NodeTokenHash,
    /// The provider's instance id, once `create` saw it.
    pub instance: Option<String>,
    pub phase: Phase,
    pub state: LaunchState,
    pub lease: Option<Lease>,
    pub body: Body,
}

/// Who may run the launch's next phase, until when (ms of the clock). An
/// empty owner is a lease given back early; `until_ms` still dates the
/// launch's last activity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    pub owner: String,
    pub until_ms: i64,
}

/// Everything else a launch keeps. Never a secret: plan access and the
/// node token travel only in requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Body {
    pub release: Release,
    /// The caller's `aura.user` label: the tenant's user id.
    pub user: String,
    /// The caller's `aura.owner` label: 8 hex of the owner hash.
    pub owner: String,
    #[serde(default)]
    pub plan: Option<PlanChoice>,
    /// When `create` first ran; the boot deadline counts from it.
    #[serde(default)]
    pub created_ms: Option<i64>,
    /// When the current wake began; its deadline counts from it.
    #[serde(default)]
    pub woke_ms: Option<i64>,
    /// Provider calls in a row that did not answer, in this phase.
    #[serde(default)]
    pub unanswered: u32,
    /// The machine's labels, as `create` made or adopted it.
    #[serde(default)]
    pub labels: std::collections::BTreeMap<String, String>,
    /// The attested `<machine>.boxd.sh`, once `boot` saw it.
    #[serde(default)]
    pub domain: Option<String>,
    /// The plans' claim templates (secret names, never secrets).
    #[serde(default)]
    pub plan_templates: Vec<serde_json::Value>,
    /// The node's validated claim answer.
    #[serde(default)]
    pub claimed: Option<NodeView>,
    #[serde(default)]
    pub secured: Secured,
    /// The failure the user saw; the headline while cleanup runs.
    #[serde(default)]
    pub failure: Option<LaunchFailure>,
    #[serde(default)]
    pub cleanup: Cleanup,
}

/// The sub-steps of `secure` already done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Secured {
    pub port: bool,
    pub challenge: bool,
    pub retain: bool,
    pub recovery: bool,
}

/// The steps of `cleanup` already confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Cleanup {
    pub plan_removed: bool,
    /// The provider no longer has a VM of this generation.
    pub vm_absent: bool,
    pub released: bool,
}

impl Launch {
    /// Labels pinned by the reservation. Model bindings and recovery labels
    /// may change later and are not part of a machine's identity.
    pub(crate) fn fixed_labels(&self) -> [(&'static str, &str); 10] {
        [
            ("aura.user", &self.body.user),
            ("aura.role", "agent"),
            ("aura.managed", "image-v1"),
            ("aura.owner", &self.body.owner),
            ("aura.install", &self.install),
            ("aura.agent", &self.member),
            ("aura.release", &self.body.release.sha256),
            ("aura.build", &self.body.release.build),
            ("aura.commit", &self.body.release.commit),
            (crate::provider::GENERATION, &self.generation),
        ]
    }

    /// A lost create may have no recorded instance yet. Once known, the
    /// immutable instance ID must also agree, even if labels were copied.
    pub(crate) fn assigned(&self, vm: &crate::provider::Vm) -> bool {
        vm.name == self.machine
            && !vm.instance.is_empty()
            && self.instance.as_ref().is_none_or(|id| id == &vm.instance)
            && self
                .fixed_labels()
                .into_iter()
                .all(|(key, value)| vm.labels.get(key).map(String::as_str) == Some(value))
    }

    /// Shared in-memory equivalent of the Postgres lease predicate.
    #[must_use]
    pub fn lease_available(&self, owner: &str, now_ms: i64, before_ms: Option<i64>) -> bool {
        self.lease.as_ref().is_none_or(|lease| {
            (lease.owner.is_empty() || lease.owner == owner || lease.until_ms < now_ms)
                && before_ms.is_none_or(|cutoff| lease.until_ms < cutoff)
        })
    }

    /// Mirror the Postgres phase update in both in-memory stores. The
    /// provider instance is written once. A delayed worker cannot redirect
    /// later claims, wake or cleanup to a different instance.
    #[must_use]
    pub fn swap_phase(&mut self, expected: Phase, owner: &str, now_ms: i64, next: &Self) -> bool {
        let holds = self.lease.as_ref().is_some_and(|lease| {
            !lease.owner.is_empty() && lease.owner == owner && lease.until_ms >= now_ms
        });
        if !holds || self.id != next.id || self.phase != expected {
            return false;
        }
        if let Some(instance) = &next.instance {
            if self.instance.as_ref().is_some_and(|old| old != instance) {
                return false;
            }
            self.instance.clone_from(&next.instance);
        }
        self.state = next.state;
        self.phase = next.phase;
        self.body.clone_from(&next.body);
        true
    }

    /// What the client is told.
    #[must_use]
    pub fn view(&self, retry_after: Option<u32>) -> LaunchView {
        LaunchView {
            id: self.id,
            phase: self.phase,
            state: self.state,
            retry_after,
            failure: self.body.failure.clone(),
            cleanup: self.cleanup_state(),
            machine: self.machine_view(),
        }
    }

    /// What cleanup did or has left, from the confirmed steps.
    #[must_use]
    pub fn cleanup_state(&self) -> CleanupState {
        match self.state {
            LaunchState::Failed => CleanupState::Done,
            LaunchState::CleanupPending => {
                crate::wire::messages::pending_cleanup(&crate::phases::cleanup::remaining(self))
            }
            _ => CleanupState::Nothing,
        }
    }

    fn machine_view(&self) -> Option<MachineView> {
        let made = self.instance.is_some() && self.state != LaunchState::Failed;
        made.then(|| MachineView {
            name: self.machine.clone(),
            ordinal: u32::from(self.ordinal),
            status: match self.state {
                LaunchState::Sleeping => MachineStatus::Hibernated,
                _ if self.body.domain.is_some() => MachineStatus::Running,
                _ => MachineStatus::Starting,
            },
            domain: self.body.domain.clone(),
            region: None,
            node: self.body.claimed.clone(),
            labels: self.body.labels.clone(),
        })
    }
}

/// The last ordinal a machine name may carry: the `smallint` the database
/// stores it in. A storage bound, not an allowance; a user has no fixed
/// number of machines.
pub const LAST_ORDINAL: u16 = 32_767;

/// The account's machine name for `ordinal`: the base, then `-<n>`.
#[must_use]
pub fn numbered(base: &str, ordinal: u16) -> String {
    if ordinal == 0 {
        base.to_owned()
    } else {
        format!("{base}-{ordinal}")
    }
}
