//! Building the hub, starting it on the machines it had and stopping it,
//! and the fleet's timers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};

use crate::cost::CostModel;
use crate::fleet::VmFleet;
use crate::github::{BotIdentity, GithubApp, RepoTokens};
use crate::mesh::{Directory, MailBook};
use crate::plans::SYNC_EVERY;
use crate::repos::RepoSync;
use crate::snapshots::{AuraBinary, SnapshotBuilder, SnapshotSettings};
use crate::{boxd, BootReporter, BootStage, CloudResult, VmProvider};
use aura_config::CloudConfig;
use aura_core_auth::Owner;
use aura_store_db::Store;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use super::store::StoreLedger;

use super::{
    choose_binary, io, load_placements, CloudHub, PlacedAgent, PlacementFile, POLL_EVERY,
    SWEEP_EVERY, TICK_EVERY, USAGE_EVERY,
};

impl CloudHub {
    /// A hub over `provider`, keeping its files in `home`
    /// (`AURA_HOME/cloud`).
    ///
    /// # Errors
    ///
    /// When `home` can't be created.
    pub fn new(
        config: CloudConfig,
        store: Arc<dyn Store>,
        home: PathBuf,
        provider: Arc<dyn VmProvider>,
        binary: AuraBinary,
    ) -> CloudResult<Arc<Self>> {
        let placements = open_placements(&home)?;
        let ledger = Arc::new(StoreLedger::new(Arc::clone(&store)));
        let parts = MachineParts::new(&config, &ledger, provider, binary, &home, &placements);
        let hub = Self::from_parts(config, store, home, ledger, parts, placements);
        hub.save_placements();
        Ok(hub)
    }

    fn from_parts(
        config: CloudConfig,
        store: Arc<dyn Store>,
        home: PathBuf,
        ledger: Arc<StoreLedger>,
        parts: MachineParts,
        placements: PlacementFile,
    ) -> Arc<Self> {
        Arc::new(Self {
            costs: CostModel::from_config(&config),
            config,
            store,
            ledger,
            fleet: parts.fleet,
            snapshots: parts.snapshots,
            directory: Directory::new(),
            mail: MailBook::new(),
            home,
            placements: Mutex::new(placements),
            repository_refresh: tokio::sync::Mutex::new(()),
            host: Mutex::new(None),
            desk: Mutex::new(None),
            reach: Mutex::new(HashMap::new()),
            links: Mutex::new(HashMap::new()),
            tracks: Mutex::new(HashMap::new()),
            replicas: super::local_fallback::Replicas::default(),
            copies: Mutex::new(HashMap::new()),
            observer: Mutex::new(None),
            copied: AtomicBool::new(false),
            trace_store: Mutex::new(None),
            commit_user: Mutex::new(super::credit::CommitUser::default()),
            run_marks: Mutex::new(HashMap::new()),
            traces_copied: Mutex::new(HashSet::new()),
            sync: Mutex::new(HashMap::new()),
            plans: Mutex::new(None),
            vault: Mutex::new(None),
            integration_calls: super::integration_calls::IntegrationCalls::default(),
            repos: Mutex::new(parts.repos),
            sessions: Mutex::new(None),
            current_owner: Mutex::new(Owner::Local),
            work: Mutex::new(HashMap::new()),
            streaming: Mutex::new(HashMap::new()),
            previews: Mutex::new(HashMap::new()),
            skills_sent: Mutex::new(HashMap::new()),
            update_outcomes: super::update_outcome::UpdateOutcomes::default(),
            sleep_checkpoints: super::checkpoint::SleepCheckpoints::default(),
            reconnects: Arc::new(tokio::sync::Semaphore::new(super::RECONNECTS_AT_ONCE)),
            reconnect_delays: Mutex::new(super::RECONNECT_DELAYS.to_vec()),
            updates: Mutex::new(HashMap::new()),
            hub_build: Mutex::new(None),
            quiet: Mutex::new(HashMap::new()),
            unsettled: Mutex::new(HashSet::new()),
            stop: CancellationToken::new(),
        })
    }

    /// A hub over boxd itself, from the cloud settings.
    ///
    /// # Errors
    ///
    /// [`CloudError::NotConfigured`] without a key; otherwise as
    /// [`Self::new`].
    pub fn from_config(
        config: CloudConfig,
        store: Arc<dyn Store>,
        home: PathBuf,
    ) -> CloudResult<Arc<Self>> {
        let provider = Arc::new(crate::BoxdProvider::from_config(&config)?);
        let binary = if cfg!(target_os = "linux") {
            choose_binary(
                config.binary.as_deref(),
                &home,
                std::env::current_exe().ok(),
            )
        } else {
            AuraBinary::Installed
        };
        Self::new(config, store, home, provider, binary)
    }

    /// Take back the machines placed agents had before this hub started,
    /// destroy machines no kept agent owns, and start the fleet's
    /// timers. `keep` are the agents that still exist (hex). What the
    /// machines made while no hub watched is copied in the background;
    /// the turns they were asked for are followed with
    /// [`Self::follow_turn`] ([`Self::unfinished_turns`]). A cloud build
    /// older than the hub starts rebuilding now, not when a turn first
    /// reads it.
    pub async fn start(self: &Arc<Self>, keep: &HashSet<String>) {
        self.start_reported(keep, &BootReporter::none()).await;
    }

    /// [`Self::start`], showing on `boot` each machine it takes back and
    /// the sweep, as the [`BootStage::Connect`] stage's waits.
    pub async fn start_reported(self: &Arc<Self>, keep: &HashSet<String>, boot: &BootReporter) {
        let hub = Arc::clone(self);
        tokio::spawn(async move { hub.hub_build().await });
        let placed = self.placed();
        let kept = placed.iter().filter(|(hex, _)| keep.contains(hex)).count();
        if kept > 0 {
            boot.log(
                BootStage::Connect,
                false,
                format!("taking back {kept} cloud machine(s)"),
            );
        }
        let repos = self.repo_sync();
        let identity = if placed.iter().any(|(_, agent)| agent.repo.is_some()) {
            repos.identity().await
        } else {
            None
        };
        for (hex, agent) in &placed {
            if !keep.contains(hex) {
                continue;
            }
            if !self
                .reconnect_placed(hex, agent, &repos, identity.as_ref(), boot)
                .await
            {
                return;
            }
        }
        self.save_placements();
        let mut owned: HashSet<String> = placed
            .iter()
            .filter(|(hex, _)| keep.contains(hex))
            .map(|(hex, _)| hex.clone())
            .collect();
        owned.extend(self.placements.lock().offline.keys().cloned());
        self.sweep_unowned(&owned, boot).await;
        for (hex, _) in self.placed() {
            self.open_link(&hex);
        }
        let hub = Arc::clone(self);
        tokio::spawn(async move { hub.catch_up().await });
        let hub = Arc::downgrade(self);
        let stop = self.stop.clone();
        tokio::spawn(async move { maintain(hub, stop).await });
    }

    async fn restore_placement(
        &self,
        hex: &str,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
        boot: &BootReporter,
    ) -> bool {
        match self.adopt_placed(hex, agent, repos, identity, boot).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                boot.log(
                    BootStage::Connect,
                    true,
                    format!("{} is gone; {} runs here again", agent.machine, agent.name),
                );
                self.placements.lock().agents.remove(hex);
                self.forget_quiet(hex);
            }
            Err(err) => {
                tracing::warn!(agent = %hex, machine = %agent.machine, error = %err, "could not reclaim machine; keeping placement");
                boot.log(
                    BootStage::Connect,
                    true,
                    format!("keeping {} for retry: {err}", agent.machine),
                );
                return false;
            }
        }
        true
    }

    async fn adopt_git_claim(
        &self,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
    ) -> CloudResult<Option<aura_core_protocol::cloud::GitClaim>> {
        let canonical = match &agent.repo {
            Some(repo) => Some(
                repos
                    .binding(repo)
                    .await?
                    .map_or_else(|| repo.clone(), |b| b.canonical),
            ),
            None => None,
        };
        let mut git = Self::git_claim(
            agent.branch.as_deref(),
            canonical.as_ref(),
            agent.repo.as_ref().map(|repo| repos.secret_name(repo)),
            identity,
        );
        self.add_commit_credit(&mut git, agent.code.as_deref(), identity);
        Ok(git)
    }

    /// Retry an unreachable machine without losing its placement or turn.
    /// Shutdown interrupts both the provider call and the retry delay.
    async fn reconnect_placed(
        &self,
        hex: &str,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
        boot: &BootReporter,
    ) -> bool {
        let Ok(agent_id) = aura_core_types::AgentId::from_hex(hex) else {
            return true;
        };
        let local = self.fallback_token(agent_id);
        loop {
            let resolved = tokio::select! {
                biased;
                () = local.cancelled() => return true,
                () = self.stop.cancelled() => return false,
                resolved = self.restore_placement(hex, agent, repos, identity, boot) => resolved,
            };
            if resolved {
                return true;
            }
            tokio::select! {
                () = self.stop.cancelled() => return false,
                () = local.cancelled() => return true,
                () = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
            }
        }
    }

    /// Take back `hex`'s machine. Only a confirmed missing machine returns
    /// `None`; lookup failures keep the placement available for retry.
    async fn adopt_placed(
        &self,
        hex: &str,
        agent: &PlacedAgent,
        repos: &RepoSync,
        identity: Option<&BotIdentity>,
        boot: &BootReporter,
    ) -> CloudResult<Option<crate::fleet::MachineView>> {
        let templates = self
            .plan_sync()
            .map(|plans| plans.templates(&agent.owner()))
            .unwrap_or_default();
        let git = self.adopt_git_claim(agent, repos, identity).await?;
        let adopted = boot
            .wait(
                BootStage::Connect,
                format!("boxd is looking up {} ({})", agent.machine, agent.name),
                Some(boxd::CALL_TIMEOUT),
                self.fleet.adopt_if_present(
                    hex,
                    &agent.zns,
                    &agent.project,
                    &agent.machine,
                    templates,
                    git,
                ),
            )
            .await?;
        if !self.placements.lock().agents.contains_key(hex) {
            self.fleet.detach(hex);
            return Ok(None);
        }
        if let Some(view) = &adopted {
            boot.log(
                BootStage::Connect,
                false,
                format!("{} is {}", agent.machine, view.state.label()),
            );
            self.place_in_directory(hex, agent, view);
        }
        Ok(adopted)
    }

    /// A cold fleet entry need not mean a missing machine: boot's lookup
    /// may have failed. Reuse the persisted claim rather than provisioning.
    pub(super) async fn existing_machine(
        &self,
        hex: &str,
        boot: &BootReporter,
    ) -> CloudResult<Option<crate::fleet::MachineView>> {
        if let Some(view) = self.fleet.view(hex) {
            return Ok(Some(view));
        }
        let placed = self.placements.lock().agents.get(hex).cloned();
        let Some(agent) = placed else { return Ok(None) };
        let repos = self.repo_sync();
        let identity = if agent.repo.is_some() {
            repos.identity().await
        } else {
            None
        };
        self.adopt_placed(hex, &agent, &repos, identity.as_ref(), boot)
            .await
    }

    /// The machine `hex` runs on, taken back from boxd first when this
    /// hub has not yet: a wake, a turn reconnect or a repeated placement
    /// needs it.
    pub(super) async fn ensure_adopted(
        &self,
        hex: &str,
        boot: &BootReporter,
    ) -> CloudResult<crate::fleet::MachineView> {
        self.existing_machine(hex, boot)
            .await?
            .ok_or_else(|| crate::CloudError::NotFound {
                what: "machine",
                name: hex.to_string(),
            })
    }

    /// Destroy this install's machines that no agent in `owned` owns.
    async fn sweep_unowned(&self, owned: &HashSet<String>, boot: &BootReporter) {
        let swept = boot
            .wait(
                BootStage::Connect,
                "boxd is listing this install's machines, to destroy those no agent owns",
                Some(boxd::CALL_TIMEOUT),
                self.fleet.sweep_orphans(owned),
            )
            .await;
        match swept {
            Ok(swept) if !swept.is_empty() => {
                tracing::info!(machines = ?swept, "destroyed cloud machines no agent owns");
                boot.log(
                    BootStage::Connect,
                    false,
                    format!("destroyed {} machine(s) no agent owns", swept.len()),
                );
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(error = %err, "could not list cloud machines");
                boot.log(
                    BootStage::Connect,
                    true,
                    format!("could not list cloud machines: {err}"),
                );
            }
        }
    }

    /// Record each machine's running cost, stop the timers and close
    /// every socket. Machines keep running, and
    /// the turns on them: the next hub follows those to their end
    /// ([`Self::unfinished_turns`]). An idle machine hibernates on boxd's
    /// backstop ([`crate::fleet::AUTO_HIBERNATE_BACKSTOP_SECS`]).
    pub fn shutdown(&self) {
        self.stop.cancel();
        // A few small appends, so the next hub starts from this total.
        self.record_accrued_now();
        for (_, link) in self.links.lock().drain() {
            link.stop.cancel();
        }
    }
}

/// The parts of a hub that make and keep this install's machines, all
/// writing their rows through one ledger.
struct MachineParts {
    fleet: Arc<VmFleet>,
    repos: Arc<RepoSync>,
    snapshots: Arc<SnapshotBuilder>,
}

impl MachineParts {
    fn new(
        config: &CloudConfig,
        ledger: &Arc<StoreLedger>,
        provider: Arc<dyn VmProvider>,
        binary: AuraBinary,
        home: &Path,
        placements: &PlacementFile,
    ) -> Self {
        let settings = crate::fleet::FleetSettings::from_config(config, placements.install.clone());
        let fleet = Arc::new(VmFleet::new(
            Arc::clone(&provider),
            Arc::clone(ledger) as Arc<dyn crate::fleet::VmLedger>,
            settings,
        ));
        let repos = Arc::new(
            RepoSync::new(
                Arc::clone(&provider),
                github_tokens(config),
                placements.install.clone(),
            )
            .with_binding_home(home),
        );
        let snapshots = Arc::new(SnapshotBuilder::new(
            provider,
            Arc::clone(ledger) as Arc<dyn crate::fleet::VmLedger>,
            SnapshotSettings {
                install: placements.install.clone(),
                size: config.size,
                isolated: config.isolated,
                aura_version: env!("CARGO_PKG_VERSION").to_string(),
                binary,
            },
            home.to_path_buf(),
        ));
        if let Some(binary) = snapshots.binary_path() {
            fleet.set_build_sidecar(crate::build_cache::sidecar_path(&binary));
        }
        Self {
            fleet,
            repos,
            snapshots,
        }
    }
}

/// The placements file in `home`, created with this install's id when
/// there is none.
fn open_placements(home: &Path) -> CloudResult<PlacementFile> {
    std::fs::create_dir_all(home).map_err(io(format!("create {}", home.display())))?;
    let placements_path = home.join("placements.json");
    let mut placements = load_placements(&placements_path);
    if placements.install.is_empty() {
        placements.install = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    }
    Ok(placements)
}

/// The GitHub App's tokens, when one is configured and usable.
fn github_tokens(config: &CloudConfig) -> Option<Arc<dyn RepoTokens>> {
    config.github_app.clone().and_then(|app| match GithubApp::new(app) {
        Ok(app) => Some(Arc::new(app) as Arc<dyn RepoTokens>),
        Err(err) => {
            tracing::warn!(error = %err, "the GitHub App can't be used; cloud agents get no GitHub access");
            None
        }
    })
}

/// The fleet's timers.
async fn maintain(hub: Weak<CloudHub>, stop: CancellationToken) {
    let mut tick = tokio::time::interval(TICK_EVERY);
    let mut poll = tokio::time::interval(POLL_EVERY);
    let mut usage = tokio::time::interval(USAGE_EVERY);
    let mut plans = tokio::time::interval(SYNC_EVERY);
    let mut sweep = tokio::time::interval(SWEEP_EVERY);
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = tick.tick() => {
                let Some(hub) = hub.upgrade() else { return };
                hub.sleep_idle_machines().await;
                hub.seed_meters().await;
            }
            _ = sweep.tick() => {
                let Some(hub) = hub.upgrade() else { return };
                hub.sweep();
            }
            _ = poll.tick() => {
                let Some(hub) = hub.upgrade() else { return };
                for agent in hub.fleet.poll().await {
                    hub.open_link(&agent);
                }
            }
            _ = usage.tick() => {
                let Some(hub) = hub.upgrade() else { return };
                hub.fleet.record_usage().await;
                hub.record_accrued().await;
            }
            _ = plans.tick() => {
                let Some(hub) = hub.upgrade() else { return };
                hub.sync_all_plans().await;
                hub.sync_vault().await;
                let repos = hub.placed_repos();
                if !repos.is_empty() {
                    hub.repo_sync().tick(&repos).await;
                }
            }
        }
    }
}
