//! One repo's local git worker: syncs the user's checkout when a landing
//! wakes it, when asked, and every [`PERIOD`], sweeping the member
//! branches that hold no work of their own after each of those syncs,
//! and checks out branches for review. Every git command on its repo runs
//! from this one task, so two never interleave.

use super::reports::{self, Report};
use crate::local_git::{self, Repo, Reviewed, SyncKind, SyncState, Synced};
use aura_core_types::AgentId;
use aura_exec_merge_queue::repo::CheckoutLock;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch, Notify};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// How often it syncs with no landing to wake it.
pub(crate) const PERIOD: Duration = Duration::from_secs(5 * 60);
/// Least time between two fetches a wake or the period starts.
pub(crate) const MIN_GAP: Duration = Duration::from_secs(15);
/// Longest one sync or checkout may take.
pub(crate) const CYCLE_LIMIT: Duration = Duration::from_secs(5 * 60);
/// Failed fetches in a row before origin reads as unavailable.
pub(crate) const FAILURES_SHOWN: u32 = 3;

/// What a worker is asked.
#[derive(Debug)]
pub(crate) enum Job {
    /// Sync now, and say how it stands
    Sync(oneshot::Sender<Result<SyncState, String>>),
    /// Check this branch out for review; the target goes back to it
    Checkout(String, oneshot::Sender<Result<String, String>>),
    /// Stash only these explicitly requested tracked files.
    Stash(
        std::path::PathBuf,
        Vec<String>,
        oneshot::Sender<Result<String, String>>,
    ),
}

/// What the desk and the worker share.
pub(crate) struct Shared {
    /// How the checkout stands, as of its last check
    pub(crate) state: watch::Sender<SyncState>,
    /// The local channels on the repo, `(channel id, coordinator)`, who
    /// hear what it does
    pub(crate) channels: Mutex<Vec<(String, AgentId)>>,
    /// The member branches of live agents, which the sweep leaves; `None`
    /// until the hub has said, and no sweep runs before it has
    pub(crate) keep: Mutex<Option<HashSet<String>>>,
}

impl Shared {
    fn channels(&self) -> Vec<(String, AgentId)> {
        crate::event_loop::subagents::lock(&self.channels).clone()
    }

    fn keep(&self) -> Option<HashSet<String>> {
        crate::event_loop::subagents::lock(&self.keep).clone()
    }
}

/// A running worker, as the desk holds it.
pub(crate) struct WorkerHandle {
    pub(crate) repo: Repo,
    pub(crate) shared: Arc<Shared>,
    jobs: mpsc::UnboundedSender<Job>,
    wake: Arc<Notify>,
    quit: CancellationToken,
    task: JoinHandle<()>,
}

impl WorkerHandle {
    /// Start a worker for `repo`, carrying on from `shared`.
    pub(crate) fn spawn(
        repo: Repo,
        shared: Arc<Shared>,
        reporter: Arc<dyn Report>,
        quit: CancellationToken,
    ) -> Self {
        let (jobs, inbox) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let worker = Worker {
            repo: repo.clone(),
            shared: Arc::clone(&shared),
            reporter,
            failures: 0,
            last_fetch: None,
        };
        let task = tokio::spawn(worker.run(inbox, Arc::clone(&wake), quit.clone()));
        Self {
            repo,
            shared,
            jobs,
            wake,
            quit,
            task,
        }
    }

    /// Whether its task ended: it stopped, or died.
    pub(crate) fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    /// Sync soon: something landed.
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }

    /// Hand it `job`. Returns whether it still takes jobs.
    pub(crate) fn send(&self, job: Job) -> bool {
        self.jobs.send(job).is_ok()
    }

    /// Stop it; a git command under way is killed with its task.
    pub(crate) fn stop(&self) {
        self.quit.cancel();
        self.task.abort();
    }

    /// Kill its task as a crash would, for tests of the restart.
    #[cfg(test)]
    pub(crate) fn kill(&self) {
        self.task.abort();
    }
}

/// What woke the worker.
enum Next {
    Cycle { paced: bool },
    Job(Job),
}

struct Worker {
    repo: Repo,
    shared: Arc<Shared>,
    reporter: Arc<dyn Report>,
    /// Failed syncs in a row
    failures: u32,
    last_fetch: Option<Instant>,
}

impl Worker {
    async fn run(
        mut self,
        mut inbox: mpsc::UnboundedReceiver<Job>,
        wake: Arc<Notify>,
        quit: CancellationToken,
    ) {
        info!(top = %self.repo.top.display(), target = %self.repo.target, "Local git worker started");
        let mut next = Next::Cycle { paced: false };
        loop {
            match next {
                Next::Cycle { paced } => {
                    if paced && !self.pace(&quit).await {
                        break;
                    }
                    // A failure is logged and kept in the state by `failed`.
                    let _ = self.cycle().await;
                    self.sweep().await;
                }
                Next::Job(job) => self.job(job).await,
            }
            next = tokio::select! {
                () = quit.cancelled() => break,
                job = inbox.recv() => match job {
                    Some(job) => Next::Job(job),
                    None => break,
                },
                () = wake.notified() => Next::Cycle { paced: true },
                () = tokio::time::sleep(PERIOD) => Next::Cycle { paced: true },
            };
        }
        info!(top = %self.repo.top.display(), "Local git worker stopped");
    }

    /// Wait out [`MIN_GAP`] since the last fetch. Returns `false` when
    /// told to quit meanwhile.
    async fn pace(&self, quit: &CancellationToken) -> bool {
        let Some(last) = self.last_fetch else {
            return true;
        };
        tokio::select! {
            () = quit.cancelled() => false,
            () = tokio::time::sleep_until(last + MIN_GAP) => true,
        }
    }

    /// Fetch and sync, and tell the channels what changed.
    async fn cycle(&mut self) -> Result<SyncState, String> {
        let _checkout = CheckoutLock::acquire(&self.repo.top)
            .await
            .map_err(|e| self.failed(e.to_string()))?;
        self.sync_locked().await
    }

    async fn sync_locked(&mut self) -> Result<SyncState, String> {
        self.last_fetch = Some(Instant::now());
        match tokio::time::timeout(CYCLE_LIMIT, local_git::sync(&self.repo)).await {
            Ok(Ok(synced)) => Ok(self.settled(synced)),
            Ok(Err(error)) => Err(self.failed(error.to_string())),
            Err(_) => Err(self.failed(format!(
                "a sync took longer than {} minutes",
                CYCLE_LIMIT.as_secs() / 60
            ))),
        }
    }

    /// A sync ran: keep and tell its state.
    fn settled(&mut self, synced: Synced) -> SyncState {
        self.failures = 0;
        let before = self.shared.state.borrow().clone();
        let note = match &synced.recovered {
            Some(recovered) => Some(reports::recovered_note(&synced.state, recovered)),
            None => reports::note_for(&before, &synced.state, synced.moved.as_ref()),
        };
        self.shared.state.send_replace(synced.state.clone());
        self.tell(note);
        synced.state
    }

    /// Delete the member branches that hold no work of their own, once
    /// the hub has said which live members' branches to leave, and tell
    /// the channels how many went.
    async fn sweep(&mut self) {
        let Some(keep) = self.shared.keep() else {
            return;
        };
        let top = self.repo.top.clone();
        match tokio::time::timeout(CYCLE_LIMIT, local_git::sweep(&top, &keep)).await {
            Ok(Ok(swept)) => self.tell(reports::swept_note(&swept)),
            Ok(Err(error)) => {
                warn!(top = %top.display(), %error, "A sweep of the member branches failed");
            }
            Err(_) => warn!(top = %top.display(), "A sweep of the member branches took too long"),
        }
    }

    /// A sync failed with `why`: shown as unavailable after
    /// [`FAILURES_SHOWN`] in a row. Returns `why`.
    fn failed(&mut self, why: String) -> String {
        self.failures += 1;
        warn!(top = %self.repo.top.display(), failures = self.failures, %why, "A local git sync failed");
        if self.failures >= FAILURES_SHOWN {
            let before = self.shared.state.borrow().clone();
            let state = SyncState {
                kind: SyncKind::Unavailable,
                reason: Some(format!("origin could not be read: {why}")),
                checked_at: Some(chrono::Utc::now()),
                ..before.clone()
            };
            let note = reports::note_for(&before, &state, None);
            self.shared.state.send_replace(state);
            self.tell(note);
        }
        why
    }

    fn tell(&self, note: Option<String>) {
        if let Some(text) = note {
            self.reporter.note(&self.shared.channels(), text);
        }
    }

    async fn job(&mut self, job: Job) {
        match job {
            Job::Sync(reply) => {
                let _ = reply.send(self.cycle().await);
            }
            Job::Stash(folder, paths, reply) => {
                let stash = local_git::stash::channel_stash(&self.repo, &folder, &paths);
                let result = tokio::time::timeout(CYCLE_LIMIT, stash)
                    .await
                    .unwrap_or_else(|_| {
                        Err("stash timed out; inspect the stash list before retrying".to_string())
                    });
                let _ = reply.send(result);
            }
            Job::Checkout(branch, reply) => {
                let _ = reply.send(self.checkout(&branch).await);
            }
        }
    }

    /// Check out `branch` for review, and say what was done.
    async fn checkout(&mut self, branch: &str) -> Result<String, String> {
        let _checkout = CheckoutLock::acquire(&self.repo.top)
            .await
            .map_err(|e| e.to_string())?;
        let checked = tokio::time::timeout(CYCLE_LIMIT, local_git::check_out(&self.repo, branch))
            .await
            .map_err(|_| "the checkout took too long; nothing more was done".to_string())?
            .map_err(|error| error.to_string())?;
        let said = match checked {
            Reviewed::CheckedOut { branch, tip } => format!(
                "checked out {branch} at {} in {} for review; check out {} to go back",
                crate::local_git::state::short(&tip),
                self.repo.top.display(),
                self.repo.target
            ),
            Reviewed::BackOnTarget => {
                let state = self.sync_locked().await?;
                format!(
                    "the checkout is back on {}: {}",
                    self.repo.target,
                    state.line()
                )
            }
            Reviewed::Elsewhere { branch, path } => {
                return Ok(format!(
                    "{branch} is checked out in another worktree at {}, a local member's; \
                     review it there",
                    path.display()
                ))
            }
        };
        self.refresh_state().await;
        self.tell(Some(format!("Local git: {said}.")));
        Ok(said)
    }

    /// Read the state again without fetching, after a checkout.
    async fn refresh_state(&mut self) {
        if let Ok(Ok(synced)) =
            tokio::time::timeout(CYCLE_LIMIT, local_git::settle(&self.repo)).await
        {
            self.settled(synced);
        }
    }
}
