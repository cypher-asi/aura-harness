//! Shared router state and its [`RouterStateConfig`] input bundle.
//!
//! Split out of `mod.rs` so the dispatch root only owns the slim
//! `create_router` mounting logic. Field visibility stays `pub(crate)`
//! because the route handlers live in sibling modules
//! (`handlers/run.rs`, `handlers/tx.rs`, `handlers/files.rs`,
//! `handlers/memory/`, `handlers/run_ws.rs`, …) and reach into the
//! state directly. External callers must always go through
//! [`RouterState::new`].

use std::sync::{Arc, RwLock};

use dashmap::DashMap;
use tokio::sync::Semaphore;

use aura_exec_tools::automaton_tools::AutomatonController;
use aura_exec_tools::domain_tools::DomainApi;
use aura_exec_tools::{ToolCatalog, ToolConfig};
use aura_model::ModelProvider;
use aura_store_db::Store;

use crate::config::NodeConfig;
use aura_engine::automaton::AutomatonBridge;
use aura_engine::scheduler::Scheduler;

use super::handlers::run_ws as ws;

/// Shared state for the router.
///
/// Fields are `pub(crate)` — external callers (including the `test_support`
/// feature and harness binaries) must go through [`RouterState::new`]. This
/// keeps the wire-up in one place instead of scattering struct literals
/// across test fixtures. (Wave 3 — T2.3.)
pub struct RouterState {
    // TODO(phase2-followup): Invariant §10 wants this bound to
    // `Arc<dyn ReadStore>`. The router itself only needs `enqueue_tx`
    // / `get_head_seq` / `has_pending_tx` (all on `ReadStore`), but it
    // also hands the store to `WsContext`, which in turn hands it to
    // `Kernel::new` — and `Kernel::new` takes `Arc<dyn Store>`.
    // Resolving this requires either (a) teaching `Kernel::new` to
    // accept a `(ReadStore, WriteHook)` pair or (b) splitting this
    // field into a `ReadStore` for the HTTP surface and a separate
    // `Store` scoped to the session/kernel construction path. Punted
    // to a follow-up phase.
    pub(crate) store: Arc<dyn Store>,
    pub(crate) scheduler: Arc<Scheduler>,
    pub(crate) config: NodeConfig,
    /// Model provider for WebSocket sessions (type-erased).
    pub(crate) provider: Arc<dyn ModelProvider + Send + Sync>,
    /// Tool configuration for WebSocket sessions.
    pub(crate) tool_config: ToolConfig,
    /// Canonical tool catalog (shared across sessions).
    pub(crate) catalog: Arc<ToolCatalog>,
    /// Domain API for specs/tasks/project/network (None if no internal token).
    pub(crate) domain_api: Option<Arc<dyn DomainApi>>,
    /// Automaton controller for dev-loop lifecycle (None when domain API unavailable).
    pub(crate) automaton_controller: Option<Arc<dyn AutomatonController>>,
    /// Concrete bridge for event subscription (same object as automaton_controller).
    pub(crate) automaton_bridge: Option<Arc<AutomatonBridge>>,
    /// tx_id (hex) -> error message for scheduling failures after 202 acceptance.
    pub(crate) failed_txs: Arc<DashMap<String, String>>,
    /// Optional memory manager for CRUD API and session injection.
    pub(crate) memory_manager: Option<Arc<aura_context_memory::MemoryManager>>,
    /// Optional skill manager for skill CRUD API and prompt injection.
    pub(crate) skill_manager: Option<Arc<RwLock<aura_context_skills::SkillManager>>>,
    /// In-TEE secrets vault (Swarm TEE phase 6). Sealed at rest when the
    /// node booted with a state cipher; `None` only in test fixtures
    /// that don't exercise the secrets routes.
    pub(crate) secrets_vault: Option<Arc<aura_store_db::SecretsVault>>,
    /// In-TEE process / automation store (Swarm TEE phase 7). Sealed
    /// at rest when the node booted with a state cipher; `None` only
    /// in test fixtures that don't exercise the process routes.
    pub(crate) process_store: Option<Arc<aura_store_db::ProcessStore>>,
    /// Best-effort trigger-metadata pusher (Swarm TEE phase 8). After
    /// every process mutation the handlers fire a background sync of
    /// `(process_id, cron, enabled, next_run_at)` — and nothing else —
    /// to the swarm gateway. No-op for local agents; `None` only in
    /// test fixtures that don't exercise registration.
    pub(crate) trigger_registrar: Option<Arc<crate::trigger_registrar::TriggerRegistrar>>,
    /// Router URL for generation proxying (from `AURA_GATEWAY_URL`).
    pub(crate) router_url: Option<String>,
    /// Bounded pool of WebSocket connection slots.
    ///
    /// Every upgrade handler (`/ws/terminal`, `/stream/:run_id`) must call
    /// [`super::handlers::run_ws::try_acquire_ws_slot`] and attach the
    /// returned permit to the spawned socket task. When the semaphore is
    /// empty, the handler short-circuits with `503 Service Unavailable`
    /// instead of tying up another tokio task.
    pub(crate) ws_slots: Arc<Semaphore>,
    /// `run_id` (UUID string) → live, reattachable chat run.
    ///
    /// Part C: each `POST /v1/run` (Chat) spawns a driver task that
    /// owns the [`crate::gateway::session::Session`] and turn execution
    /// independently of any WebSocket. `WS /stream/:run_id` becomes a
    /// thin adapter that replays the run's history and continues live,
    /// so a dropped server↔harness socket can be re-established without
    /// killing the turn. Multiple attaches to the same run are allowed.
    pub(crate) chat_runs: crate::gateway::session::chat_run::ChatRunRegistry,
    /// Every agent spawned on this node, from any session. Shared so
    /// agents outlive the request that started them.
    pub(crate) agent_host: aura_engine::AgentHost,
    /// This node as a cloud machine's node (inert unless
    /// `AURA_CLOUD_NODE=1`): its claim, sealed agents, host sampler.
    pub(crate) cloud: Arc<crate::cloud_node::CloudNode>,
    /// A single workspace seed session shared by every connection.
    pub(super) seed: Arc<super::handlers::cloud::SeedSlot>,
    /// The project's setup of this machine, run once after the seed.
    pub(super) setup: Arc<super::handlers::cloud::SetupSlot>,
    /// The cloud node's half of the mesh.
    pub(crate) mesh: Arc<super::handlers::cloud::MeshNode>,
    /// Fixed at boot, shared by every clone of the router.
    pub(super) managed_runner: super::handlers::cloud::ManagedMode,
    /// The runner started by a hub or staged by the managed API.
    pub(crate) queue:
        Arc<tokio::sync::Mutex<Option<Arc<aura_exec_merge_queue::runner::QueueRunner>>>>,
    /// The cloud build cache a runner's node serves once its publisher
    /// opened it (`handlers/cloud/builds`).
    pub(crate) builds: super::handlers::cloud::BuildCacheSlot,
}

/// Input bundle for [`RouterState::new`].
///
/// Grouped into a single parameter struct so we don't have to thread 13
/// positional arguments through every test and binary. Optional fields
/// mirror the ones that default to `None` on the router state.
pub struct RouterStateConfig {
    /// Store handle for HTTP/WS endpoints. See the TODO on
    /// [`RouterState::store`] — the type is conceptually
    /// `Arc<dyn ReadStore>` (Invariant §10) but is still `Arc<dyn Store>`
    /// while the kernel constructor expects the combined trait.
    pub store: Arc<dyn Store>,
    pub scheduler: Arc<Scheduler>,
    pub config: NodeConfig,
    pub provider: Arc<dyn ModelProvider + Send + Sync>,
    pub tool_config: ToolConfig,
    pub catalog: Arc<ToolCatalog>,
    pub domain_api: Option<Arc<dyn DomainApi>>,
    pub automaton_controller: Option<Arc<dyn AutomatonController>>,
    pub automaton_bridge: Option<Arc<AutomatonBridge>>,
    pub memory_manager: Option<Arc<aura_context_memory::MemoryManager>>,
    pub skill_manager: Option<Arc<RwLock<aura_context_skills::SkillManager>>>,
    pub secrets_vault: Option<Arc<aura_store_db::SecretsVault>>,
    pub process_store: Option<Arc<aura_store_db::ProcessStore>>,
    pub trigger_registrar: Option<Arc<crate::trigger_registrar::TriggerRegistrar>>,
    pub router_url: Option<String>,
}

impl RouterState {
    /// Build a router state from the given configuration.
    ///
    /// `failed_txs` is always initialized fresh — there is no legitimate
    /// reason to share that map across `RouterState` instances.
    #[must_use]
    pub fn new(cfg: RouterStateConfig) -> Self {
        let limits = aura_config::loaded().subagent;
        let agent_host = aura_engine::AgentHost::new(
            cfg.store.clone(),
            cfg.scheduler.clone(),
            aura_engine::AgentHostConfig {
                max_depth: limits.max_depth,
                max_running: limits.max_running,
            },
        );
        let cloud = crate::cloud_node::CloudNode::new(&cfg.config);
        let mesh = super::handlers::cloud::MeshNode::new(Arc::clone(&cloud));
        if cloud.enabled() {
            agent_host.set_remote_router(Arc::new(super::handlers::cloud::MeshRouter(Arc::clone(
                &mesh,
            ))));
        }
        Self {
            store: cfg.store,
            scheduler: cfg.scheduler,
            config: cfg.config,
            provider: cfg.provider,
            tool_config: cfg.tool_config,
            catalog: cfg.catalog,
            domain_api: cfg.domain_api,
            automaton_controller: cfg.automaton_controller,
            automaton_bridge: cfg.automaton_bridge,
            failed_txs: Arc::new(DashMap::new()),
            memory_manager: cfg.memory_manager,
            skill_manager: cfg.skill_manager,
            secrets_vault: cfg.secrets_vault,
            process_store: cfg.process_store,
            trigger_registrar: cfg.trigger_registrar,
            router_url: cfg.router_url,
            ws_slots: Arc::new(Semaphore::new(ws::MAX_WS_CONNS_PER_NODE)),
            chat_runs: Arc::new(DashMap::new()),
            agent_host,
            seed: Arc::default(),
            setup: Arc::default(),
            cloud,
            mesh,
            managed_runner: super::handlers::cloud::ManagedMode::from_env(),
            queue: Arc::default(),
            builds: Arc::default(),
        }
    }
}

impl RouterState {
    /// The cloud-node state, for the claim socket.
    #[must_use]
    pub(crate) fn cloud_node(&self) -> Arc<crate::cloud_node::CloudNode> {
        Arc::clone(&self.cloud)
    }

    /// Keep this cloud machine awake while it works with no hub
    /// connected, until the process ends.
    pub(crate) fn start_keepalive(&self) {
        tokio::spawn(super::handlers::cloud::keep_awake(self.clone()));
    }

    /// Start, in the background, the merge queue runner this cloud node
    /// hosted before it last stopped, when it kept its spec. Called
    /// before the router serves, so a hub start waits for it.
    pub(crate) fn resume_queue_runner(&self) {
        // The task ends on its own; its outcome is in the log.
        let _ = super::handlers::cloud::resume_saved_runner(self);
    }

    /// Watch the merge queue runner this cloud node hosts, and restart
    /// the node when its lease renewal stalls: the machine's watchdog,
    /// on only under systemd (`handlers/cloud/queue_watchdog`).
    pub(crate) fn start_queue_watchdog(&self) {
        if self.managed_runner.is_ordinary() {
            tokio::spawn(super::handlers::cloud::watch_queue(self.clone()));
        }
    }

    /// Publish and serve the cloud build cache while this cloud node
    /// hosts a merge queue runner (`handlers/cloud/builds`).
    pub(crate) fn start_build_publisher(&self) {
        tokio::spawn(super::handlers::cloud::publish_builds(self.clone()));
    }
}

impl Clone for RouterState {
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            scheduler: self.scheduler.clone(),
            config: self.config.clone(),
            provider: self.provider.clone(),
            tool_config: self.tool_config.clone(),
            catalog: self.catalog.clone(),
            domain_api: self.domain_api.clone(),
            automaton_controller: self.automaton_controller.clone(),
            automaton_bridge: self.automaton_bridge.clone(),
            failed_txs: self.failed_txs.clone(),
            memory_manager: self.memory_manager.clone(),
            skill_manager: self.skill_manager.clone(),
            secrets_vault: self.secrets_vault.clone(),
            process_store: self.process_store.clone(),
            trigger_registrar: self.trigger_registrar.clone(),
            router_url: self.router_url.clone(),
            ws_slots: self.ws_slots.clone(),
            chat_runs: self.chat_runs.clone(),
            agent_host: self.agent_host.clone(),
            seed: self.seed.clone(),
            setup: self.setup.clone(),
            cloud: self.cloud.clone(),
            mesh: self.mesh.clone(),
            managed_runner: self.managed_runner.clone(),
            queue: self.queue.clone(),
            builds: self.builds.clone(),
        }
    }
}
