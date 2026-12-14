//! The cloud hub: this app's side of every cloud agent.
//!
//! The hub owns the machine fleet, the snapshot builder, the record
//! mirror and the mesh sockets. It moves an agent's single writer to a
//! cloud machine ([`CloudHub::place`]) and back ([`CloudHub::recall`]),
//! drives a cloud agent's turns over the node's wire API
//! ([`CloudHub::run_turn`]) and carries mail between the local
//! [`AgentHost`] and the nodes.
//!
//! ## Invariants
//!
//! - **One writer per agent.** An agent is placed only while the event
//!   loop holds it idle; the local kernel does not write for a placed
//!   agent, and a recalled agent is sealed on its node before the local
//!   kernel writes again. The [`aura_core_types::SystemKind::Placement`]
//!   row marks each move.
//! - **The local store is the main copy.** Every page a node commits is
//!   checked ([`crate::replica::verify_page`]) and appended
//!   verbatim; a bad page stops the mirror for that agent and is never
//!   written. Agents it spawned on its machine are copied too, but only
//!   ones named by a `spawn_agent` row of a record already verified.
//! - **Nothing that matters stays only on a machine.** The session
//!   checkpoint, the trace runs and, before each sleep, a patch of the
//!   machine's changes are copied here too; [`CloudHub::sync_status`]
//!   says how current each copy is.
//! - **A turn outlives the hub.** It is marked on its placement
//!   ([`TurnMark`]) once its prompt is sent and unmarked only when its
//!   end is seen, so a hub that quits or crashes leaves it running and
//!   the next one follows it ([`CloudHub::follow_turn`]). At startup the
//!   next hub also copies whatever its other machines did meanwhile,
//!   waking only sleeping ones that may have changed.
//! - **The boxd key never leaves the hub.** Machines get the env
//!   allowlist of [`crate::machine_env`] and their tokens over
//!   boxd's authenticated `Exec`.
//!
//! ## Failure modes
//!
//! - A node that can't be reached keeps its agent placed; turns fail with
//!   the node's error and the HOST tab shows it. Recall retries on the
//!   next attempt.
//! - A patch that doesn't apply is saved under
//!   `AURA_HOME/cloud/<agent>/` and reported, never dropped.
//! - A machine deleted outside aura: Bring back applies the patch saved
//!   at its last sleep; work done since that sleep is lost.
//! - A followed turn whose run is gone (it ended and was reaped, or the
//!   node restarted) is settled from the record: a reply after its head
//!   is a finished turn, none a failed one.
//! - Mail a node sent that no hub acked is sent again to the next hub;
//!   one hub run drops repeats it already delivered, so mail delivered
//!   just before a crash can arrive twice.
//!
//! ## Submodules
//!
//! - [`store`]: the machine ledger writer and the record mirror's sink
//!   over the main store.
//! - [`plans`]: users' plan credentials from the vault, for their
//!   machines' boxd plan secrets.
//! - [`node_client`]: HTTP calls to one cloud node.
//! - [`setup`]: `aura cloud setup`, which puts a boxd API key in
//!   `AURA_HOME/.env`.

mod adoption;
pub mod assets;
mod build_source;
mod busy;
mod catch_up;
mod checkpoint;
mod checkpoint_aura;
mod credit;
mod disk_full;
mod follow;
mod integration_calls;
mod kept;
mod lifecycle;
mod links;
mod local_fallback;
mod machine_files;
mod machine_work;
mod machines;
mod marks;
mod meters;
mod mirror;
pub mod node_client;
mod node_log;
mod node_update;
mod outbound;
mod outcomes;
mod persist;
mod place;
mod place_snapshot;
mod placed_region;
mod plan_push;
pub mod plans;
mod previews;
mod pull;
pub mod queue_runner;
mod reach;
mod recall;
mod recall_anyway;
mod reconnect;
mod reopen;
mod repository_refresh;
mod request;
mod retired_owner;
mod revive;
mod saved;
mod seed;
mod session;
pub mod setup;
mod skills;
mod spawns_done;
mod state;
pub mod store;
#[doc(hidden)]
pub mod test_support;
mod turn;
mod turn_input;
mod unsaved;
mod update_outcome;
mod vault;

pub use self::adoption::BroughtHome;
pub use self::busy::WAITING;
pub use self::checkpoint::CheckpointResult;
pub use self::integration_calls::{HubIntegrations, MAX_CALLS_IN_FLIGHT};
pub use self::kept::KeptCheckpoint;
pub use self::marks::TurnMark;
pub use self::node_log::MAX_NODE_LOG_LINES;
pub use self::node_update::{outdated_note, ToolsDecision, COMMIT_TOOLS};
pub use self::outbound::map_outbound;
pub use self::outcomes::{CommitsOutcome, PatchOutcome, PullOutcome};
pub use self::persist::SyncStatus;
pub use self::plan_push::{PlanResync, RESYNC_AT_ONCE};
pub use self::reach::{MailDesk, Reach};
pub use self::reconnect::{RECONNECTED, RECONNECTING, RECONNECTS_AT_ONCE, RECONNECT_DELAYS};
pub use self::request::{cloud_policy, TurnAsk, TurnSkills};
pub use self::saved::{saved_cloud_agents, saved_placements, SavedPlacement};
pub use self::skills::SkillsDelivery;
pub use self::turn::{RemoteEvent, WORKING};
pub use self::unsaved::UnsavedWork;
pub use self::update_outcome::UpdateNotice;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use crate::cost::{CostMeter, CostModel, CostSample};
use crate::fleet::VmFleet;
use crate::github::{BotIdentity, RepoRef};
use crate::mesh::{Directory, MailBook};
use crate::plans::PlanSync;
use crate::repos::RepoSync;
use crate::snapshots::{AuraBinary, SnapshotBuilder};
use crate::{CloudError, CloudResult};
use aura_agent::checkpoint::Checkpoints;
use aura_agent_kernel::RecordObserver;
use aura_config::CloudConfig;
pub use aura_core_auth::Owner;
use aura_core_protocol::cloud::{HostStats, MeshFrame};
use aura_core_types::{AgentId, Placement};
use aura_engine::AgentHost;
use aura_store_db::Store;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use self::store::{agent_id_of, StoreLedger};

/// How often idle machines are checked for sleep.
const TICK_EVERY: Duration = Duration::from_secs(5);
/// How often every machine is re-read from boxd.
const POLL_EVERY: Duration = Duration::from_secs(30);
/// How often meters are read.
const USAGE_EVERY: Duration = Duration::from_secs(300);
/// How often a running agent's record is mirrored while a turn runs.
const MIRROR_EVERY: Duration = Duration::from_secs(5);
/// How often every awake machine's record is copied, for the hints a
/// dropped socket lost.
const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// Limit on the copies made before a machine sleeps (records, session,
/// traces and the patch of its changes).
const COPY_BEFORE_SLEEP: Duration = Duration::from_secs(90);
/// Cost samples kept per machine.
const MAX_SAMPLES: usize = 720;
/// Longest a turn may run on a node before the hub gives up on it.
const TURN_TIMEOUT: Duration = Duration::from_secs(6 * 60 * 60);
/// Limit on applying the project's changes on a new machine.
const APPLY_TIMEOUT: Duration = Duration::from_secs(120);
/// Limit on the short git scripts run on a machine (branching, marking a
/// pull, bundling its branch).
const GIT_SCRIPT_TIMEOUT: Duration = Duration::from_secs(120);
/// Limit on git work in the project folder here (applying a patch,
/// fetching an agent's branch).
const LOCAL_GIT_TIMEOUT: Duration = Duration::from_secs(120);

/// `commit` as shown: its first 12 characters.
fn short_commit(commit: &str) -> String {
    commit.chars().take(12).collect()
}

/// What the hub needs to move an agent to a cloud machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceRequest {
    /// The agent.
    pub agent: AgentId,
    /// Its ZNS id.
    pub agent_zns: String,
    /// Its display name.
    pub name: String,
    /// Its code (`RE36`), for the machine name.
    pub code: Option<String>,
    /// Project id.
    pub project_id: String,
    /// Project folder on this machine.
    pub project_dir: PathBuf,
    /// Build command for the project snapshot; detected when `None`.
    pub build_command: Option<String>,
    /// A cloud parent whose machine to fork instead of restoring the
    /// project snapshot. Only forked when the parent has the same owner.
    pub fork_from: Option<AgentId>,
    /// The user placing it, who owns it from now on: its machine spends
    /// this user's plans, and only this user can manage it.
    pub owner: Owner,
    /// That user's display name, for "placed by" notices here.
    pub owner_name: Option<String>,
    /// Start the agent's branch from `origin`'s latest main, without this
    /// computer's unpushed commits or uncommitted changes: a channel
    /// member works on its own task, not on whatever is open here. A move
    /// the user makes (`false`) takes their work along.
    pub clean: bool,
}

/// What a new machine gets of its project's GitHub repository.
#[derive(Default)]
struct RepoShare {
    /// Effective remote; the original key below still selects the machine secret.
    canonical: Option<RepoRef>,
    /// The repository, when origin is on GitHub.
    repo: Option<RepoRef>,
    /// Its secret's name, once boxd holds it.
    secret: Option<String>,
    /// The App's bot, who the agent commits as.
    identity: Option<BotIdentity>,
}

/// The project here, packed for a new machine.
struct PackedProject {
    /// Its HEAD.
    head: String,
    /// The commits made since the snapshot, as a git bundle.
    bundle: Option<Vec<u8>>,
    /// How many files differ from HEAD: they stay on the hub.
    changed: usize,
}

/// Where a placed agent lives, kept in `AURA_HOME/cloud/placements.json`
/// so a restarted hub takes its machines back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedAgent {
    /// Agent ZNS id.
    pub zns: String,
    /// Display name.
    pub name: String,
    /// The agent's code (`RUS207`), naming it as its commits' author.
    /// `None` in files from before codes were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Project id.
    pub project: String,
    /// Project folder on this machine.
    pub project_dir: PathBuf,
    /// Machine name.
    pub machine: String,
    /// The boxd region the machine lives in (`""`: the home region), so
    /// a restarted hub asks for it there even when the cloud settings
    /// now name another region. `None` in files from before regions
    /// were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// The user who placed it (kept on this machine only; boxd sees the
    /// owner tag). `None` in files from before owners: the local user.
    /// A zOS owner from before zID reads as nobody's ([`retired_owner`]).
    #[serde(
        default,
        deserialize_with = "retired_owner::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub owner: Option<Owner>,
    /// That user's display name, for notices here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    /// The agent's branch on its machine, and here once its commits come
    /// back. `None` in files from before agent branches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The project's GitHub repository, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<RepoRef>,
    /// The branch's tip last fetched here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_tip: Option<String>,
    /// Agents it spawned on its machine (hex ids), named in its record
    /// or a spawned agent's; their records are copied with its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<String>,
    /// The turn its machine was asked for that no hub has seen end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<TurnMark>,
    /// When a hub put its machine to sleep with everything on it copied
    /// here, Unix milliseconds; `None` once it may have woken since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slept_ms: Option<u64>,
}

impl PlacedAgent {
    /// The user who placed it.
    #[must_use]
    pub fn owner(&self) -> Owner {
        self.owner.clone().unwrap_or(Owner::Local)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PlacementFile {
    /// Placed agents by hex id.
    #[serde(default)]
    agents: BTreeMap<String, PlacedAgent>,
    /// Machines left untouched during an explicit offline handback.
    #[serde(default)]
    offline: BTreeMap<String, PlacedAgent>,
    /// The last placement chosen in each project, for new agents.
    #[serde(default)]
    projects: BTreeMap<String, Placement>,
    /// This install's id, the label every machine carries.
    #[serde(default)]
    install: String,
}

/// The latest host sample of a machine, the samples cost is estimated
/// from, and its running cost.
#[derive(Debug, Clone, Default)]
struct HostTrack {
    latest: Option<HostStats>,
    samples: Vec<CostSample>,
    meter: CostMeter,
}

/// One open mesh socket.
struct Link {
    frames: mpsc::UnboundedSender<MeshFrame>,
    stop: CancellationToken,
}

/// This app's side of every cloud agent.
pub struct CloudHub {
    managed: Option<Arc<crate::managed::ManagedProvider>>,
    config: CloudConfig,
    store: Arc<dyn Store>,
    ledger: Arc<StoreLedger>,
    fleet: Arc<VmFleet>,
    snapshots: Arc<SnapshotBuilder>,
    costs: CostModel,
    directory: Directory,
    mail: MailBook,
    home: PathBuf,
    placements: Mutex<PlacementFile>,
    transfers: Mutex<HashMap<AgentId, Arc<tokio::sync::Mutex<()>>>>,
    repository_refresh: tokio::sync::Mutex<()>,
    host: Mutex<Option<AgentHost>>,
    /// Where requests to the agents placed agents reach are filed.
    desk: Mutex<Option<Arc<dyn MailDesk>>>,
    /// The agents each placed agent (hex) reaches through the hub.
    reach: Mutex<HashMap<String, Vec<Reach>>>,
    links: Mutex<HashMap<String, Link>>,
    tracks: Mutex<HashMap<String, HostTrack>>,
    /// One copy per agent at a time: its record, session or runs.
    replicas: local_fallback::Replicas,
    /// Agents with a background copy running, and whether another hint
    /// came in while it ran ([`Self::copy_soon`]).
    copies: Mutex<HashMap<AgentId, bool>>,
    /// The hub's cloud builds a merge queue runner rejected: never
    /// installed on a runner again ([`queue_runner`]'s rollback)
    rejected_runner_builds: Mutex<HashSet<String>>,
    /// Sees every entry copied here, as it sees what local kernels write.
    observer: Mutex<Option<Arc<dyn RecordObserver>>>,
    /// Set when a copy brought entries, until the app looks
    /// ([`Self::take_copied`]).
    copied: AtomicBool,
    /// The main trace store, where cloud agents' runs are copied.
    trace_store: Mutex<Option<Arc<aura_store_db::TraceStore>>>,
    /// The user's GitHub account and their credit choice, for the commit
    /// credit each machine is told ([`credit`])
    commit_user: Mutex<credit::CommitUser>,
    /// What each copied run held when stored, by run id.
    run_marks: Mutex<HashMap<String, persist::RunMark>>,
    /// The agents whose trace runs were copied since the app last looked
    /// ([`Self::take_traces_copied`]).
    traces_copied: Mutex<HashSet<AgentId>>,
    /// How current each placed agent's copy is.
    sync: Mutex<HashMap<AgentId, SyncStatus>>,
    /// Users' plan tokens as boxd secrets; `None` until the app hands
    /// the hub its credentials.
    plans: Mutex<Option<Arc<PlanSync>>>,
    /// Host-bound vault entries as boxd secrets; `None` without a vault.
    vault: Mutex<Option<Arc<crate::vault_sync::EntrySync>>>,
    /// The app's integrations, run for cloud agents ([`integration_calls`]).
    integration_calls: integration_calls::IntegrationCalls,
    /// Projects' GitHub tokens as boxd secrets.
    repos: Mutex<Arc<RepoSync>>,
    /// The app's session checkpoints: a placed agent's node continues
    /// the conversation its local session had.
    sessions: Mutex<Option<Checkpoints>>,
    /// The user signed in here: local agents act as this user.
    current_owner: Mutex<Owner>,
    /// What each link's node has under way for its agent, by agent hex.
    work: Mutex<HashMap<String, machine_work::MachineWork>>,
    /// The `task` sub-agents each link's node says are done ([`spawns_done`]).
    spawns_done: Mutex<spawns_done::SpawnsDone>,
    /// The chat run each agent's turn is streamed from, by agent hex.
    streaming: Mutex<HashMap<String, turn_input::StreamedRun>>,
    /// Each machine's preview links, by agent hex ([`previews`]).
    previews: Mutex<HashMap<String, previews::MachinePreviews>>,
    /// Reconnects to running machines under way, at most
    /// [`RECONNECTS_AT_ONCE`].
    reconnects: Arc<tokio::sync::Semaphore>,
    /// How long to wait between tries to reach a node.
    reconnect_delays: Mutex<Vec<std::time::Duration>>,
    /// One update of a node at a time, by agent hex.
    updates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// The digest of the hub's cloud build, with the size and time of the
    /// file it was read from ([`Self::hub_build`])
    hub_build: Mutex<Option<node_update::BuildSeen>>,
    /// Old nodes that can't say what they run, by agent (hex)
    quiet: Mutex<HashMap<String, node_update::Quiet>>,
    /// Runs whose turn the hub stopped watching without knowing it ended:
    /// their marks stay ([`Self::end_turn_mark`]).
    unsettled: Mutex<HashSet<String>>,
    /// The skills last sent to each agent's node ([`skills`]).
    skills_sent: Mutex<HashMap<String, skills::Sent>>,
    /// How each agent's last node update went ([`update_outcome`])
    update_outcomes: update_outcome::UpdateOutcomes,
    /// Members checkpointed before their machines sleep ([`checkpoint`])
    sleep_checkpoints: checkpoint::SleepCheckpoints,
    /// Placed agents let go of at start, until the app takes them
    /// ([`Self::take_brought_home`])
    brought_home: Mutex<Vec<adoption::BroughtHome>>,
    stop: CancellationToken,
}

impl std::fmt::Debug for CloudHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudHub")
            .field("home", &self.home)
            .finish_non_exhaustive()
    }
}

fn io(context: impl Into<String>) -> impl FnOnce(std::io::Error) -> CloudError {
    let context = context.into();
    move |err| CloudError::io(context, err)
}

/// The aura binary the base snapshot gets: `AURA_CLOUD_BINARY`, else
/// `<home>/bin/aura` when it exists, else the running executable.
fn choose_binary(env: Option<&Path>, home: &Path, current_exe: Option<PathBuf>) -> AuraBinary {
    if let Some(path) = env {
        tracing::info!(path = %path.display(), "cloud aura binary from AURA_CLOUD_BINARY");
        return AuraBinary::Upload(path.to_path_buf());
    }
    let built = crate::snapshots::cloud_binary_path(home);
    if built.is_file() {
        tracing::info!(path = %built.display(), "cloud aura binary from the cloud home");
        return AuraBinary::Upload(built);
    }
    match current_exe {
        Some(path) => {
            tracing::info!(path = %path.display(), "cloud aura binary is the running executable");
            AuraBinary::Upload(path)
        }
        None => AuraBinary::Installed,
    }
}

fn load_placements(path: &Path) -> CloudResult<PlacementFile> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|err| CloudError::io(format!("decode {}", path.display()), err.into())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(PlacementFile::default()),
        Err(err) => Err(CloudError::io(format!("read {}", path.display()), err)),
    }
}

/// The agent id a ZNS id has; re-exported for callers of the hub.
#[must_use]
pub fn zns_agent(zns: &str) -> AgentId {
    agent_id_of(zns)
}

#[cfg(test)]
mod tests;
