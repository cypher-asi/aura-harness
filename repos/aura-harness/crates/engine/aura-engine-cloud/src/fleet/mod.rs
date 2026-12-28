//! The machine of every cloud agent and its lifecycle.
//!
//! ```text
//! Provisioning -> Claiming -> Ready <-> Busy
//!                               |  idle
//!                               v
//!                  (Standby) -> Hibernated -> Waking -> Ready
//! any -> Destroying (archive) ; any -> Error
//! ```
//!
//! ## Invariants
//!
//! - One machine per cloud agent; the fleet is the only code that
//!   creates, sleeps, wakes or destroys agent machines, and the only
//!   writer of their ledger rows ([`VmLedger`]).
//! - A machine with work in flight ([`VmFleet::begin_work`]) is never
//!   put to sleep.
//! - Direct-provider node tokens are minted here, held in memory only, and sent to the
//!   node over boxd's authenticated `Exec` (`aura node claim --stdin`).
//!   Managed startup receives its token from the authenticated fleet API instead.
//!   After a hub restart the machine is claimed again with fresh tokens.
//! - Claims of one agent's node go one at a time, through its claim gate:
//!   two at once would leave the node holding a token other than the one
//!   kept here.
//! - A node gets its owner's plan routes as they stand before its next
//!   work, and its machine lists every plan secret they name (see
//!   `routes`).
//! - A machine's domain is pinned to its node's port before the hub calls
//!   the node (see `domain`): a server an agent starts there never takes
//!   it.
//! - The hub's aura build goes to machines packed, a few at a time (see
//!   `build_upload`).
//!
//! ## Failure modes
//!
//! A failed claim destroys the new machine (it would be unreachable) and
//! records an `error` row. A machine that disappears is dropped with an
//! `error` row. Usage calls refused for a non-admin key are remembered,
//! and costs fall back to the estimate.

mod build_fetch;
mod build_push;
mod build_upload;
mod claim;
mod configure;
mod domain;
mod keep;
mod machine_claim;
mod managed_probe;
mod managed_start;
mod model_revision;
mod node_reach;
mod node_token;
mod provision;
mod revive;
mod routes;
mod settings;
mod teardown;
pub(crate) use teardown::ArchiveSource;
mod unkept;
mod update;
mod usage;
mod wake;

pub use self::build_fetch::BUILD_SOURCE_FACT;
pub use self::keep::{Ended, KeptMachine, MachineEnd};
pub use self::node_token::NodeToken;
pub use self::revive::Revival;
pub use self::settings::FleetSettings;
pub use self::update::{
    build_digest, NodeUpdate, INSTALL_BINARY, PREVIOUS_BINARY, RESTORE_PREVIOUS, ROLL_BACK_BINARY,
};
pub use self::wake::{IdleMachine, WorkGuard};

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aura_config::BoxdToken;
use aura_core_protocol::cloud::{GitClaim, PlanTemplate, VaultEnv};
use aura_core_types::{VmEvent, VmPayload, VmResources};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::names::LABEL_OWNER;
use crate::provider::{MachineInfo, MachineOrigin, UsageReading, VmProvider};

/// Command a node is claimed with; reads a [`NodeClaim`] on stdin and
/// prints a [`NodeClaimed`].
pub const CLAIM_COMMAND: &str = "aura node claim --stdin";
/// Limit on a claim.
pub const CLAIM_TIMEOUT: Duration = Duration::from_secs(60);
/// boxd's own hibernation backstop for agent machines, seconds.
pub const AUTO_HIBERNATE_BACKSTOP_SECS: u32 = 1800;
/// boxd's idle auto-suspend for agent machines: off. Nothing talks to a
/// machine while its hub is away, and boxd's default (30 s) would freeze
/// it during the first quiet tool run; the hub's idle timer and the
/// hibernation backstop still put idle machines to sleep.
pub const AUTO_SUSPEND_SECS: u32 = 0;

/// Writes machine rows to ledger agents. Implemented by the hub over its
/// store; a failure to write is logged by the implementation, never
/// allowed to stop the fleet.
pub trait VmLedger: Send + Sync {
    /// Append `payload` to the ledger agent `ledger_zns`.
    fn record(&self, ledger_zns: &str, payload: &VmPayload);
}

/// A ledger that keeps rows in memory, for tests and previews.
#[derive(Debug, Default)]
pub struct MemoryLedger(Mutex<Vec<(String, VmPayload)>>);

impl MemoryLedger {
    /// Rows so far.
    #[must_use]
    pub fn rows(&self) -> Vec<(String, VmPayload)> {
        self.0.lock().clone()
    }

    /// Events written to `ledger`, in order.
    #[must_use]
    pub fn events(&self, ledger: &str) -> Vec<VmEvent> {
        self.0
            .lock()
            .iter()
            .filter(|(zns, _)| zns == ledger)
            .map(|(_, row)| row.event)
            .collect()
    }
}

impl VmLedger for MemoryLedger {
    fn record(&self, ledger_zns: &str, payload: &VmPayload) {
        self.0
            .lock()
            .push((ledger_zns.to_string(), payload.clone()));
    }
}

/// Where a cloud agent's machine is in its lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VmState {
    /// Being created.
    Provisioning,
    /// Created; its node is taking the hub's tokens.
    Claiming,
    /// Running, nothing in flight.
    Ready,
    /// Running a turn, a command or a sync.
    Busy,
    /// On standby (memory in RAM).
    Standby,
    /// Hibernated (memory on disk).
    Hibernated,
    /// Coming back from sleep.
    Waking,
    /// Being destroyed.
    Destroying,
    /// Something failed.
    Error(String),
}

impl VmState {
    /// Short label for the footer and HOST.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Provisioning => "creating",
            Self::Claiming => "claiming",
            Self::Ready => "ready",
            Self::Busy => "busy",
            Self::Standby => "standby",
            Self::Hibernated => "asleep",
            Self::Waking => "waking",
            Self::Destroying => "destroying",
            Self::Error(_) => "error",
        }
    }

    /// Whether the machine is asleep.
    #[must_use]
    pub const fn is_asleep(&self) -> bool {
        matches!(self, Self::Standby | Self::Hibernated)
    }

    /// Whether the machine is up and its node answers.
    #[must_use]
    pub const fn is_awake(&self) -> bool {
        matches!(self, Self::Ready | Self::Busy)
    }
}

/// A cloud agent's machine as the UI and the hub see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineView {
    /// Agent, hex.
    pub agent: String,
    /// Owner tag of the user it belongs to.
    pub owner: String,
    /// Project id.
    pub project: String,
    /// Ledger agent ZNS id.
    pub ledger: String,
    /// The machine.
    pub machine: MachineInfo,
    /// Lifecycle state.
    pub state: VmState,
    /// Work in flight.
    pub busy: u32,
    /// Seconds since the last work ended (0 while busy).
    pub idle_secs: u64,
    /// Seconds until it hibernates, while idle.
    pub sleeps_in_secs: Option<u64>,
    /// The last meter reading.
    pub usage: Option<UsageReading>,
    /// Whether boxd refused usage calls (not an org admin key).
    pub usage_denied: bool,
    /// When the fleet last saw it, Unix milliseconds.
    pub seen_ms: u64,
}

/// What to provision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisionRequest {
    /// Agent id, hex.
    pub agent: String,
    /// Agent ZNS id, for the ledger name.
    pub agent_zns: String,
    /// The agent's code (`RE36`), for the machine name.
    pub code: Option<String>,
    /// Project id.
    pub project: String,
    /// Machine name to use; derived from the code and id when `None`.
    pub name: String,
    /// What to make it from.
    pub origin: MachineOrigin,
    /// Agents on the copy to seal (forks).
    pub seal: Vec<String>,
    /// Owner tag of the user placing the agent ([`names::owner_tag`]).
    pub owner: String,
    /// Concrete model selected for managed placement, if specified.
    pub model: Option<String>,
    /// The owner's plan secrets the machine lists (only theirs; forks
    /// inherit their parent's, which must have the same owner).
    pub secrets: Vec<String>,
    /// How the machine's node calls the owner's plans (sent in its claim).
    pub plans: Vec<PlanTemplate>,
    /// The owner's host-bound vault entries the machine lists and its
    /// node exports (C1)
    pub vault_env: Vec<VaultEnv>,
    /// The project's repository secret the machine lists too
    /// ([`names::repo_secret`]), when the project is on GitHub.
    pub repo_secret: Option<String>,
    /// The agent's branch and how its git reaches GitHub (sent in its
    /// claim).
    pub git: Option<GitClaim>,
    /// The hub's aura build to install before the node's first claim, when
    /// the snapshot it starts from has another: its first turn then runs
    /// the hub's build without waiting for an update.
    pub update_to: Option<Vec<u8>>,
}

struct Entry {
    owner: String,
    plans: Vec<PlanTemplate>,
    /// Whether its node holds `plans`: not until a claim sends them, and
    /// not again once they change ([`VmFleet::set_plans`]).
    plans_sent: bool,
    /// The vault entries its node exports ([`VmFleet::set_vault_env`])
    vault_env: Vec<VaultEnv>,
    /// The secrets the machine lists, as boxd last said; empty until
    /// looked up at its first claim that names plan secrets.
    attached: Vec<String>,
    git: Option<GitClaim>,
    project: String,
    ledger: String,
    machine: MachineInfo,
    state: VmState,
    busy: u32,
    idle_since: Instant,
    /// This hub powered up the slot but has no receipt yet. Only this
    /// case may idle back to sleep without an authenticated claim.
    awaiting_wake_claim: bool,
    node_token: Option<BoxdToken>,
    /// When its node took [`Self::node_token`]: the token opens nothing
    /// after [`NODE_TOKEN_LIFE`], so it is claimed again after
    /// [`RECLAIM_AFTER`].
    claimed_at: Option<Instant>,
    /// What the node answered its last claim with; 0 until claimed.
    node_protocol: u32,
    /// The git tools its node offered at its last claim; empty until
    /// claimed, and from nodes before the merge queue.
    node_tools: Vec<String>,
    /// The features its node named at its last claim; empty until
    /// claimed, and from nodes before them.
    node_features: Vec<String>,
    /// The build its node reported at its last claim (the digest of its
    /// executable); `None` until claimed, and from nodes before it.
    node_build: Option<String>,
    /// The hub build this fleet last installed on the machine. A node
    /// that reports another build after it (a cloud build too old to say)
    /// isn't updated again with the same one.
    installed_build: Option<String>,
    usage: Option<UsageReading>,
    seen_ms: u64,
    /// Whether boxd has the idle settings the machine keeps working by
    /// while no hub talks to it ([`VmFleet::run_alone`]).
    idle_set: bool,
    /// Whether the machine's domain is pinned to its node, this hub run
    /// ([`VmFleet::pin_agent_domain`]).
    domain_pinned: bool,
}

/// How long a node token opens its node (`docs/cloud-isolation.md` I6).
pub const NODE_TOKEN_LIFE: Duration = Duration::from_secs(24 * 60 * 60);

/// A claim this old is renewed: at the next wake, or by
/// [`VmFleet::reclaim_stale`] while its machine is awake and idle; a
/// runner's or provider's by [`VmFleet::renew_machine_claims`].
pub const RECLAIM_AFTER: Duration = Duration::from_secs(20 * 60 * 60);

/// Every cloud agent's machine.
pub struct VmFleet {
    /// Test transport for the validated slot; never load a node URL from config.
    #[cfg(test)]
    pub(crate) managed_probe_base: Option<String>,
    provider: Arc<dyn VmProvider>,
    ledger: Arc<dyn VmLedger>,
    settings: FleetSettings,
    machines: Mutex<HashMap<String, Entry>>,
    usage_denied: Mutex<bool>,
    /// One wake and claim per agent at a time: two claims at once would
    /// leave the node holding a token other than the one kept here.
    wakes: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Turns to upload the hub's build to a machine.
    build_uploads: tokio::sync::Semaphore,
    /// The build packed last, packed again only when it changes.
    packed_build: tokio::sync::Mutex<build_upload::PackedBuild>,
    /// The runner's cached build the hub's build may be fetched as.
    cached_builds: build_fetch::CachedBuilds,
    /// The hub's build pushed once into a runner's cache.
    pushed_builds: build_push::PushedBuilds,
    /// The claims of machines that run no agent (the merge queue runner,
    /// the build provider), by machine name, renewed before they expire.
    machine_claims: Mutex<HashMap<String, machine_claim::MachineClaim>>,
}

fn random_token() -> BoxdToken {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    BoxdToken::new(hex::encode(bytes))
}

impl VmFleet {
    /// A fleet over `provider`, writing rows to `ledger`.
    #[must_use]
    pub fn new(
        provider: Arc<dyn VmProvider>,
        ledger: Arc<dyn VmLedger>,
        settings: FleetSettings,
    ) -> Self {
        Self {
            provider,
            ledger,
            settings,
            #[cfg(test)]
            managed_probe_base: None,
            machines: Mutex::new(HashMap::new()),
            usage_denied: Mutex::new(false),
            wakes: Mutex::new(HashMap::new()),
            build_uploads: tokio::sync::Semaphore::new(build_upload::BUILD_UPLOADS_AT_ONCE),
            packed_build: tokio::sync::Mutex::new(None),
            cached_builds: build_fetch::CachedBuilds::default(),
            pushed_builds: build_push::PushedBuilds::default(),
            machine_claims: Mutex::new(HashMap::new()),
        }
    }

    /// The provider, for snapshot builds and the hub's own calls.
    #[must_use]
    pub fn provider(&self) -> Arc<dyn VmProvider> {
        Arc::clone(&self.provider)
    }

    /// The settings.
    #[must_use]
    pub const fn settings(&self) -> &FleetSettings {
        &self.settings
    }

    fn row(&self, ledger: &str, payload: &VmPayload) {
        self.ledger.record(ledger, payload);
    }

    fn base_row(event: VmEvent, machine: &MachineInfo) -> VmPayload {
        VmPayload {
            region: (!machine.region.is_empty()).then(|| machine.region.clone()),
            resources: Some(VmResources {
                vcpu: machine.vcpu,
                memory_bytes: machine.memory_bytes,
                disk_bytes: machine.disk_bytes,
            }),
            isolated: machine.isolated,
            status: Some(machine.status.as_str().to_string()),
            owner: machine.labels.get(LABEL_OWNER).cloned(),
            ..VmPayload::new(event, machine.id.clone(), machine.name.clone())
        }
    }

    /// The gate `agent`'s wakes and claims go through, one at a time.
    fn claim_gate(&self, agent: &str) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(self.wakes.lock().entry(agent.to_string()).or_default())
    }

    /// The node token the hub calls `agent`'s node with.
    #[must_use]
    pub fn node_token(&self, agent: &str) -> Option<BoxdToken> {
        self.machines
            .lock()
            .get(agent)
            .and_then(|e| e.node_token.clone())
    }

    /// Snapshot the destination and credential together. A concurrent replacement
    /// must never send the new node's bearer to the previous node.
    pub(crate) fn claimed_machine(&self, agent: &str) -> Option<(MachineInfo, BoxdToken)> {
        let machines = self.machines.lock();
        let entry = machines.get(agent)?;
        Some((entry.machine.clone(), entry.node_token.clone()?))
    }

    /// Every machine of `owner`, sorted by agent.
    #[must_use]
    pub fn views_of(&self, owner: &str) -> Vec<MachineView> {
        self.views()
            .into_iter()
            .filter(|view| view.owner == owner)
            .collect()
    }

    /// `agent`'s machine as it stands.
    #[must_use]
    pub fn view(&self, agent: &str) -> Option<MachineView> {
        let machines = self.machines.lock();
        Some(self.entry_view(agent, machines.get(agent)?))
    }

    fn entry_view(&self, agent: &str, entry: &Entry) -> MachineView {
        let idle = Instant::now().saturating_duration_since(entry.idle_since);
        let sleeps_in = (entry.busy == 0
            && matches!(entry.state, VmState::Ready | VmState::Standby)
            && !self.settings.idle_hibernate.is_zero())
        .then(|| self.settings.idle_hibernate.saturating_sub(idle).as_secs());
        MachineView {
            agent: agent.to_string(),
            owner: entry.owner.clone(),
            project: entry.project.clone(),
            ledger: entry.ledger.clone(),
            machine: entry.machine.clone(),
            state: entry.state.clone(),
            busy: entry.busy,
            idle_secs: if entry.busy > 0 { 0 } else { idle.as_secs() },
            sleeps_in_secs: sleeps_in,
            usage: entry.usage.clone(),
            usage_denied: *self.usage_denied.lock(),
            seen_ms: entry.seen_ms,
        }
    }

    /// Every machine, sorted by agent.
    #[must_use]
    pub fn views(&self) -> Vec<MachineView> {
        let mut agents: Vec<String> = self.machines.lock().keys().cloned().collect();
        agents.sort();
        agents.iter().filter_map(|agent| self.view(agent)).collect()
    }

    /// Whether `agent` has a machine.
    #[must_use]
    pub fn has(&self, agent: &str) -> bool {
        self.machines.lock().contains_key(agent)
    }
}

#[cfg(test)]
mod tests;
