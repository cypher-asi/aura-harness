//! Building the hub, starting it on the machines it had and stopping it,
//! and the fleet's timers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};

use crate::cost::CostModel;
use crate::fleet::VmFleet;
use crate::github::{GithubApp, RepoTokens};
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
    choose_binary, io, load_placements, CloudHub, PlacementFile, POLL_EVERY, SWEEP_EVERY,
    TICK_EVERY, USAGE_EVERY,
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
        hub.write_placements(&hub.placements.lock())?;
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
            managed: None,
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
            transfers: Mutex::default(),
            repository_refresh: tokio::sync::Mutex::new(()),
            host: Mutex::new(None),
            desk: Mutex::new(None),
            reach: Mutex::new(HashMap::new()),
            links: Mutex::new(HashMap::new()),
            tracks: Mutex::new(HashMap::new()),
            replicas: super::local_fallback::Replicas::default(),
            copies: Mutex::new(HashMap::new()),
            rejected_runner_builds: Mutex::new(HashSet::new()),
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
            spawns_done: Mutex::default(),
            streaming: Mutex::new(HashMap::new()),
            previews: Mutex::new(HashMap::new()),
            skills_sent: Mutex::new(HashMap::new()),
            update_outcomes: super::update_outcome::UpdateOutcomes::default(),
            sleep_checkpoints: super::checkpoint::SleepCheckpoints::default(),
            brought_home: Mutex::new(Vec::new()),
            reconnects: super::reconnect::ReconnectPolicy::default(),
            updates: Mutex::new(HashMap::new()),
            hub_build: Mutex::new(None),
            quiet: Mutex::new(HashMap::new()),
            unsettled: Mutex::new(HashSet::new()),
            stop: CancellationToken::new(),
        })
    }

    /// Desktop hub using only the signed-in Aura API fleet, even before activation.
    /// No local Boxd token, org, network or snapshot is a launch authority.
    ///
    /// # Errors
    /// Client configuration or local hub state could not be initialized.
    pub fn managed(
        auth: Arc<aura_auth::AuthManager>,
        store: Arc<dyn Store>,
        home: PathBuf,
    ) -> CloudResult<Arc<Self>> {
        Self::from_managed(crate::managed::ManagedProvider::new(auth)?, store, home)
    }

    /// Start a managed agent fleet using a cloud grant, not a desktop session.
    ///
    /// # Errors
    /// Invalid grant identity or local hub state.
    pub fn granted(
        auth: Arc<aura_auth::AuthManager>,
        grant: Arc<dyn crate::AgentGrant>,
        store: Arc<dyn Store>,
        home: PathBuf,
    ) -> CloudResult<Arc<Self>> {
        Self::from_managed(
            crate::managed::ManagedProvider::new(auth)?.with_grant(grant)?,
            store,
            home,
        )
    }

    fn from_managed(
        provider: crate::managed::ManagedProvider,
        store: Arc<dyn Store>,
        home: PathBuf,
    ) -> CloudResult<Arc<Self>> {
        let provider = Arc::new(provider);
        let mut config = CloudConfig::defaults();
        config.fork_on_spawn = false;
        config.size = aura_config::MachineSize::S2x8;
        let binary = if cfg!(target_os = "linux") {
            choose_binary(
                config.binary.as_deref(),
                &home,
                std::env::current_exe().ok(),
            )
        } else {
            AuraBinary::Installed
        };
        let mut hub = Self::new(config, store, home, provider.clone(), binary)?;
        Arc::get_mut(&mut hub)
            .ok_or_else(crate::managed::reconnect::refused)?
            .managed = Some(provider);
        Ok(hub)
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
        self.sweep_and_release(placed, keep, boot).await;
        for (hex, _) in self.placed() {
            self.open_link(&hex);
        }
        let hub = Arc::clone(self);
        tokio::spawn(async move { hub.catch_up().await });
        let hub = Arc::downgrade(self);
        let stop = self.stop.clone();
        tokio::spawn(async move { maintain(hub, stop).await });
    }

    /// Destroy the machines no agent in `keep` (or kept for recovery)
    /// owns, then let go of the `placed` agents not kept in the background
    /// ([`Self::release_unkept`]).
    async fn sweep_and_release(
        self: &Arc<Self>,
        placed: Vec<(String, super::PlacedAgent)>,
        keep: &HashSet<String>,
        boot: &BootReporter,
    ) {
        let (kept, unkept): (Vec<_>, Vec<_>) = placed
            .into_iter()
            .partition(|(hex, _)| self.managed_fleet() || keep.contains(hex));
        let mut owned: HashSet<String> = kept.into_iter().map(|(hex, _)| hex).collect();
        owned.extend(self.placements.lock().offline.keys().cloned());
        self.sweep_unowned(&owned, boot).await;
        if !unkept.is_empty() {
            let hub = Arc::clone(self);
            tokio::spawn(async move { hub.release_unkept(unkept).await });
        }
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
                github_tokens(
                    config.github_app.as_ref(),
                    "cloud agents get no GitHub access",
                ),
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
                request_builds: true,
                light_first: true,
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
    let mut placements = load_placements(&placements_path)?;
    if placements.install.is_empty() {
        placements.install = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    }
    Ok(placements)
}

/// The tokens of GitHub App `app` (the self-hosting override), when one
/// is configured and usable; `without` says what goes without it.
fn github_tokens(
    app: Option<&aura_config::GithubAppConfig>,
    without: &str,
) -> Option<Arc<dyn RepoTokens>> {
    app.cloned().and_then(|app| match GithubApp::new(app) {
        Ok(app) => Some(Arc::new(app) as Arc<dyn RepoTokens>),
        Err(err) => {
            tracing::warn!(error = %err, "a GitHub App can't be used; {without}");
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
                // Node tokens run out after a day (`docs/cloud-isolation.md` I6).
                hub.fleet.reclaim_stale().await;
                hub.fleet.renew_machine_claims().await;
                hub.sync_all_plans().await;
                hub.sync_vault().await;
                tick_repos(&hub).await;
            }
        }
    }
}

/// Keep every repository token the hub holds fresh: the members' of
/// placed projects, and the build provider's read-only and the merge
/// queue runner's tokens, which last an hour too.
async fn tick_repos(hub: &CloudHub) {
    // A grant-backed placement records the relay destination only. Its
    // machine never receives a repository secret.
    if hub.grant_backed() {
        return;
    }
    let writer = hub.repo_sync();
    let repos = hub.placed_repos();
    if !repos.is_empty() {
        writer.tick(&repos).await;
    }
    for twin in [writer.reader(), writer.lander()] {
        let held = twin.synced();
        if !held.is_empty() {
            twin.tick(&held).await;
        }
    }
}
