//! The hub's side of the local git agent ([`crate::local_git`]): one
//! worker per repo of the channels whose coordinator runs on this
//! computer, keeping the user's checkout in step with what lands.
//!
//! - [`supervisor`]: which repos get a worker; starting them again when
//!   they die and stopping them when no local channel is left.
//! - [`worker`]: one repo's syncs and review checkouts.
//! - [`reports`]: what the channels hear.
//! - [`tool`]: the coordinator's `local_git` tool.
//!
//! ## Invariants
//!
//! - Only a coordinator that runs here gets a worker: not one on a cloud
//!   machine, being moved, or saved on one while the cloud is down
//!   (`CloudState::runs_here`). A channel whose coordinator runs on a
//!   cloud machine is left out, and its coordinator is told why.
//! - One worker per repo (its common git dir), however many local
//!   channels are on it, so git commands on a repo never interleave.
//! - The loop's stall sweep (every minute) refreshes which workers run
//!   ([`refresh`]): a worker whose task ended is started again then,
//!   carrying on its state. Workers are not agents: nothing archives them.
//! - A landing in a repo's merge queue wakes its worker
//!   ([`LocalGitDesk::landed`]); no coordinator has to ask.
//! - Every refresh gives the workers the member branches of live agents
//!   ([`live_member_branches`]), which their sweeps leave; a worker
//!   sweeps nothing before it has them. Archiving members gives them the
//!   new set and wakes them ([`members_changed`]).
//! - `AURA_LOCAL_GIT=off` starts none.

pub(crate) mod reports;
pub(crate) mod supervisor;
pub(crate) mod tool;
pub(crate) mod worker;

#[cfg(test)]
mod tests;

use super::subagents::{lock, AgentHub};
use super::LoopState;
use crate::local_git::SyncState;
use aura_core_types::AgentId;
use aura_ui::events::ChannelSummary;
use aura_ui::UiCommand;
use reports::{HubReport, Report};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use worker::{Job, WorkerHandle};

/// The setting that turns the local git agent off.
pub(crate) const ENV_SWITCH: &str = "AURA_LOCAL_GIT";

/// A channel whose coordinator runs here, with its project's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalChannel {
    pub(crate) channel_id: String,
    pub(crate) coordinator: AgentId,
    pub(crate) folder: PathBuf,
}

/// The channels of `summaries` whose coordinator is in `here`, and why
/// each coordinator with a project left out has no local git agent.
pub(crate) fn local_channels(
    summaries: &[ChannelSummary],
    here: &HashSet<AgentId>,
) -> (Vec<LocalChannel>, HashMap<AgentId, String>) {
    let mut local = Vec::new();
    let mut why_not = HashMap::new();
    for channel in summaries.iter().filter(|channel| !channel.archived) {
        let Ok(coordinator) = AgentId::from_hex(&channel.coordinator_id) else {
            continue;
        };
        let Some(folder) = channel.project.as_ref().map(|project| &project.folder) else {
            continue;
        };
        if folder.is_empty() {
            continue;
        }
        if !here.contains(&coordinator) {
            let why = "you run on a cloud machine; the local git agent runs only for a \
                       coordinator on the user's computer";
            why_not.insert(coordinator, why.to_string());
            continue;
        }
        local.push(LocalChannel {
            channel_id: channel.id.clone(),
            coordinator,
            folder: PathBuf::from(folder),
        });
    }
    (local, why_not)
}

/// What the loop gave the desk when it started it.
struct Started {
    report: Arc<dyn Report>,
    quit: CancellationToken,
}

/// The hub's local git workers.
#[derive(Default)]
pub(crate) struct LocalGitDesk {
    inner: Mutex<Inner>,
    started: OnceLock<Started>,
    /// A refresh is under way: the next sweep's waits for none
    refreshing: AtomicBool,
}

#[derive(Default)]
struct Inner {
    /// Each repo's worker, by common git dir
    workers: HashMap<PathBuf, WorkerHandle>,
    /// The repo of each local coordinator with a worker
    of_coordinator: HashMap<AgentId, PathBuf>,
    /// Why each coordinator left out has no worker
    why_not: HashMap<AgentId, String>,
    /// The newest landing each repo's worker was woken for
    last_landing: HashMap<PathBuf, String>,
}

/// Whether `AURA_LOCAL_GIT` turns the agent off.
fn turned_off() -> bool {
    std::env::var(ENV_SWITCH).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "off" | "0" | "false" | "no"
        )
    })
}

/// Start the desk of `hub`: its workers report to the channels through
/// `commands` and stop with `quit`. Does nothing when started already or
/// turned off.
pub(crate) fn start(
    hub: &Arc<AgentHub>,
    commands: mpsc::Sender<UiCommand>,
    quit: CancellationToken,
) {
    if turned_off() {
        tracing::info!("The local git agent is off ({ENV_SWITCH})");
        return;
    }
    let report = Arc::new(HubReport {
        hub: Arc::downgrade(hub),
        commands,
    });
    let _ = hub
        .coordinated
        .local_git
        .started
        .set(Started { report, quit });
}

/// Refresh which local git workers run, from the channels and where
/// their coordinators run. The repos are read on a task of its own, so
/// the loop doesn't wait for git.
pub(crate) async fn refresh(state: &LoopState<'_>) {
    let desk = &state.hub.coordinated.local_git;
    if desk.started.get().is_none() || desk.refreshing.swap(true, Ordering::AcqRel) {
        return;
    }
    let summaries = super::channels::channel_summaries(&state.hub)
        .await
        .unwrap_or_default();
    let mut here = HashSet::new();
    for channel in &summaries {
        if let Ok(coordinator) = AgentId::from_hex(&channel.coordinator_id) {
            if state.cloud.runs_here(coordinator).await {
                here.insert(coordinator);
            }
        }
    }
    let (channels, why_not) = local_channels(&summaries, &here);
    let keep = live_member_branches(&state.hub);
    let hub = Arc::clone(&state.hub);
    tokio::spawn(async move {
        let desk = &hub.coordinated.local_git;
        let _done = Refreshed(&desk.refreshing);
        let mut wanted = supervisor::resolve(channels, why_not).await;
        wanted.keep = keep;
        if let Some(started) = desk.started.get() {
            desk.apply(wanted, &started.report, &started.quit);
        }
    });
}

/// The member branches of the agents that are neither archived nor
/// removed: those the workers' sweeps never delete.
pub(crate) fn live_member_branches(hub: &AgentHub) -> HashSet<String> {
    lock(&hub.registry)
        .agents()
        .iter()
        .filter(|agent| !agent.archived && !agent.removed)
        .map(|agent| {
            crate::isolation::member::member_branch(
                agent.definition.as_deref(),
                &agent.agent_id().to_hex(),
            )
        })
        .collect()
}

/// Agents were archived: the workers sweep the branches no live member
/// owns any more soon ([`LocalGitDesk::members_changed`]).
pub(crate) fn members_changed(hub: &AgentHub) {
    let desk = &hub.coordinated.local_git;
    if desk.started.get().is_none() {
        return;
    }
    desk.members_changed(&live_member_branches(hub));
}

/// Clears the refresh flag however the refresh ends, a panic included.
struct Refreshed<'a>(&'a AtomicBool);

impl Drop for Refreshed<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// How `coordinator` is told no worker runs for it.
fn no_worker(inner: &Inner, coordinator: AgentId) -> String {
    let why = inner.why_not.get(&coordinator).map_or(
        "your channel has no project in a git repository with an origin, or the agent hasn't \
         started yet (it starts within a minute of the hub)",
        String::as_str,
    );
    format!("no local git agent runs for your channel: {why}")
}

impl LocalGitDesk {
    /// The worker of `coordinator`'s repo, or why it has none.
    fn with_worker<T>(
        &self,
        coordinator: AgentId,
        act: impl FnOnce(&WorkerHandle) -> T,
    ) -> Result<T, String> {
        if self.started.get().is_none() && turned_off() {
            return Err(format!(
                "the local git agent is turned off ({ENV_SWITCH}=off)"
            ));
        }
        let inner = lock(&self.inner);
        let worker = inner
            .of_coordinator
            .get(&coordinator)
            .and_then(|common| inner.workers.get(common));
        match worker {
            Some(worker) => Ok(act(worker)),
            None => Err(no_worker(&inner, coordinator)),
        }
    }

    /// How `coordinator`'s checkout stands, or why it has no worker.
    pub(crate) fn state_of(&self, coordinator: AgentId) -> Result<SyncState, String> {
        self.with_worker(coordinator, |worker| worker.shared.state.borrow().clone())
    }

    /// A watch of `coordinator`'s checkout state, for tests to wait on.
    #[cfg(test)]
    pub(crate) fn watch(
        &self,
        coordinator: AgentId,
    ) -> Result<tokio::sync::watch::Receiver<SyncState>, String> {
        self.with_worker(coordinator, |worker| worker.shared.state.subscribe())
    }

    /// Kill every worker's task as a crash would, and wait until they
    /// ended.
    #[cfg(test)]
    pub(crate) async fn kill_workers(&self) {
        lock(&self.inner)
            .workers
            .values()
            .for_each(WorkerHandle::kill);
        for _ in 0..10_000 {
            if lock(&self.inner)
                .workers
                .values()
                .all(WorkerHandle::is_finished)
            {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("the killed workers never ended");
    }

    /// The `<members_now>` line for `coordinator`; `None` without a worker.
    pub(crate) fn status_line(&self, coordinator: AgentId) -> Option<String> {
        let state = self.state_of(coordinator).ok()?;
        Some(format!("- local git: {}\n", state.line()))
    }

    /// Hand `coordinator`'s worker the job `make` builds around its
    /// reply, and wait for the answer.
    pub(crate) async fn ask<T>(
        &self,
        coordinator: AgentId,
        make: impl FnOnce(oneshot::Sender<Result<T, String>>) -> Job,
    ) -> Result<T, String> {
        let (reply, answer) = oneshot::channel();
        let job = make(reply);
        if !self.with_worker(coordinator, |worker| worker.send(job))? {
            return Err("the local git agent is restarting; ask again in a minute".to_string());
        }
        answer
            .await
            .map_err(|_| "the local git agent stopped before it answered; ask again".to_string())?
    }

    /// The queue of the repo whose common git dir is `common` moved, its
    /// newest landing now `newest`: its worker syncs soon when that is
    /// one it wasn't woken for.
    pub(crate) fn landed(&self, common: &Path, newest: Option<String>) {
        let Some(newest) = newest else {
            return;
        };
        let mut inner = lock(&self.inner);
        if inner.last_landing.get(common) == Some(&newest) {
            return;
        }
        inner.last_landing.insert(common.to_path_buf(), newest);
        if let Some(worker) = inner.workers.get(common) {
            worker.wake();
        }
    }
}
