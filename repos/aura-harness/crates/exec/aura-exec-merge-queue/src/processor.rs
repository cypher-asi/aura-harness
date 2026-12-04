//! A repo's merge queue at work: takes pushes, keeps them on disk, and
//! lands them one at a time.
//!
//! ## Invariants
//!
//! - The queue file is the queue. Every change is made to the file under
//!   its lock ([`QueueStore::update_archiving`]) and only then announced, so
//!   processes sharing a queue never overwrite each other and the
//!   announcements never run ahead of the file.
//! - Only a [`Processor`], which holds the repo's [`ProcessorLock`] for
//!   as long as it lives, recovers the queue and lands entries. One
//!   entry runs at a time ([`QueueState::claim_next`]).
//! - Recovery happens once the lock is held, before the landing lease is
//!   waited for: an entry left running then was cut off by its
//!   processor's crash, so it goes back in its place, or fails once it
//!   was interrupted [`Limits::max_attempts`] times. A planned stop put
//!   its run back uncharged already (`stop.rs`). Git locks a crash left
//!   are cleared first, once no git works in the repo (`stale_locks`).
//!   Every claim recovers
//!   too, in the same change: the processor runs one step at a time, so
//!   an entry still running at a claim is one whose end was never saved.
//! - A processor that panics starts again ([`MergeQueue::run`]).
//! - A run stuck past [`Limits::stall`] in a step other than its checks
//!   is cut off and its entries go back in their place, charged one
//!   attempt, as after a crash: the processor never hangs for good on
//!   a step that won't end.
//! - An entry that runs past [`Limits::entry_timeout`] fails, unless it
//!   landed before its time ran out ([`Integrator::landed`]); one whose
//!   branch waits past [`Limits::queued_ttl`] since its last push
//!   expires.
//! - An entry that ran into a hold ([`RunOutcome::Held`]) goes back to
//!   its place uncharged and is announced as [`QueueEvent::Held`]; the
//!   queue starts nothing until the hold's retry time, or until the
//!   target moves when the hold waits for that.
//! - A drained queue starts no step until its drain ends or runs out
//!   ([`MergeQueue::drain_for`]).

use crate::batch::Planner;
use crate::entry::{EntryId, MergeEntry, MergeRequest};
use crate::error::QueueError;
use crate::integrate::{Integrator, RepoPaths};
use crate::live::Feed;
use crate::report::Hold;
use crate::state::{Enqueued, QueueState, RunOutcome};
use crate::store::{ProcessorLock, QueueStore};
use chrono::Utc;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, Mutex, Notify};

/// How often a processor looks for pushes queued by another process, and
/// how often a waiting one retries the lock.
const POLL: Duration = Duration::from_secs(15);
/// How long a processor waits after failing to save before trying again.
const SAVE_RETRY: Duration = Duration::from_secs(30);
/// Longest the check whether a timed-out entry landed may take.
const LANDED_CHECK: Duration = Duration::from_secs(120);

/// The queue's limits.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Times an entry may be interrupted by a crash before it fails; a
    /// planned stop doesn't count (`stop.rs`)
    pub max_attempts: u32,
    /// Longest one entry may run
    pub entry_timeout: Duration,
    /// Longest a run may stay in a step other than its checks (fetching
    /// and merging, landing) before the processor cuts it off and puts
    /// its entries back ([`Processor::step_renewing`])
    pub stall: Duration,
    /// Longest an entry may wait after its branch's last push
    pub queued_ttl: chrono::Duration,
    /// Finished entries kept in the queue file; older ones move to the
    /// history file, which keeps every one
    pub keep_finished: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            entry_timeout: Duration::from_secs(3 * 60 * 60),
            stall: Duration::from_secs(30 * 60),
            queued_ttl: chrono::Duration::hours(24),
            keep_finished: 100,
        }
    }
}

/// Something changed in a queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEvent {
    /// An entry was queued, updated or started.
    Changed,
    /// An entry was merged or failed.
    Finished(Box<MergeEntry>),
    /// An entry ran into a problem that isn't its own, and the queue
    /// holds: the entry is back in its place.
    Held {
        /// The entry, queued again
        entry: Box<MergeEntry>,
        /// Why the queue holds
        hold: Hold,
    },
}

/// A repo's merge queue. Clones share it.
#[derive(Clone)]
pub struct MergeQueue {
    inner: Arc<Inner>,
}

struct Inner {
    repo: RepoPaths,
    store: QueueStore,
    /// The queue as this process last read or wrote it
    seen: Mutex<QueueState>,
    wake: Notify,
    events: broadcast::Sender<QueueEvent>,
    integrator: Arc<dyn Integrator>,
    limits: Limits,
    /// The hold last mirrored from another queue, announced once
    /// ([`MergeQueue::mirror`])
    mirrored_hold: std::sync::Mutex<Option<Hold>>,
    /// Its runs' steps as they happen ([`crate::live`])
    feed: Feed,
    /// What the last checks of mirrored runs against the target found
    /// ([`MergeQueue::settle_landed_runs`])
    landed: std::sync::Mutex<landed::LandedMemo>,
    /// Whether it may start a step ([`drain`])
    drain: std::sync::Mutex<drain::Drain>,
    /// The lease call under way, timed ([`watchdog`])
    renewals: watchdog::Watch,
    /// Why the next stop charges its run, when it is for trouble ([`stop`])
    charge: std::sync::Mutex<Option<String>>,
}

impl MergeQueue {
    /// Open `repo`'s queue. Nothing is recovered or changed until a
    /// [`Processor`] takes it.
    ///
    /// # Errors
    /// The queue file can't be read.
    pub async fn open(
        repo: RepoPaths,
        integrator: Arc<dyn Integrator>,
        limits: Limits,
    ) -> Result<Self, QueueError> {
        let store = QueueStore::new(repo.queue_dir());
        let loading = store.clone();
        let (state, _) = blocking(move || loading.load()).await?;
        let (events, _) = broadcast::channel(256);
        let feed = integrator.feed().unwrap_or_default();
        let inner = Inner {
            repo,
            store,
            seen: Mutex::new(state),
            wake: Notify::new(),
            events,
            integrator,
            limits,
            mirrored_hold: std::sync::Mutex::new(None),
            feed,
            landed: std::sync::Mutex::default(),
            drain: std::sync::Mutex::default(),
            renewals: watchdog::Watch::default(),
            charge: std::sync::Mutex::default(),
        };
        Ok(Self {
            inner: Arc::new(inner),
        })
    }

    /// Its live feed: each run's steps and output as they happen, its
    /// own runs' or those a mirrored runner sends ([`crate::live`]).
    #[must_use]
    pub fn feed(&self) -> &Feed {
        &self.inner.feed
    }

    /// Each run's whole log, as this queue's runs wrote it.
    #[must_use]
    pub fn run_logs(&self) -> crate::live::RunLogs {
        self.inner.repo.run_logs()
    }

    /// The repo this queue lands entries in.
    #[must_use]
    pub fn repo(&self) -> &RepoPaths {
        &self.inner.repo
    }

    /// Record that entry `id` at `head` changes `files`
    /// ([`QueueState::record_files`]); returns whether it did.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn record_files(
        &self,
        id: &EntryId,
        head: &str,
        files: Vec<String>,
    ) -> Result<bool, QueueError> {
        let (id, head) = (id.clone(), head.to_string());
        let recorded = self
            .change(move |state| state.record_files(&id, &head, files))
            .await?;
        if recorded {
            self.announce(QueueEvent::Changed);
        }
        Ok(recorded)
    }

    /// Hear what changes in this process from now on.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<QueueEvent> {
        self.inner.events.subscribe()
    }

    /// Every entry, oldest first, as the file has them now; what this
    /// process saw last when the file can't be read (logged).
    pub async fn entries(&self) -> Vec<MergeEntry> {
        let store = self.inner.store.clone();
        match blocking(move || store.load()).await {
            Ok((state, _)) => {
                let entries = state.entries.clone();
                *self.inner.seen.lock().await = state;
                entries
            }
            Err(error) => {
                tracing::warn!(%error, "Could not read the merge queue; showing the last one read");
                self.inner.seen.lock().await.entries.clone()
            }
        }
    }

    /// The live entries and the newest `finished` finished ones, oldest
    /// first, from the queue file and then its history; and how many
    /// finished entries are older still. What this process saw last when
    /// the files can't be read (logged).
    pub async fn page(&self, finished: usize) -> QueuePage {
        let store = self.inner.store.clone();
        let read = blocking(move || {
            let (state, _) = store.load()?;
            let page = page_of(&state, finished, |skip, take| {
                store
                    .history()
                    .newest_since(state.history_from(), state.history, skip, take)
            })?;
            let page = page::with_holds(page, &state);
            Ok((state, page))
        })
        .await;
        match read {
            Ok((state, page)) => {
                *self.inner.seen.lock().await = state;
                self.with_live_stages(page)
            }
            Err(error) => {
                tracing::warn!(%error, "Could not read the merge queue; showing the last one read");
                let seen = self.inner.seen.lock().await.clone();
                let page = page_of(&seen, finished, |_, _| Ok(Vec::new())).unwrap_or_default();
                // A hold is no less a hold for the file being unreadable.
                page::with_holds(page, &seen)
            }
        }
    }

    /// Queue `request` and wake the processor.
    ///
    /// # Errors
    /// The queue can't be saved; the request is not queued then.
    pub async fn enqueue(&self, request: MergeRequest) -> Result<Enqueued, QueueError> {
        let now = Utc::now();
        let enqueued = self
            .change(move |state| state.enqueue(request, now))
            .await?;
        self.inner.wake.notify_one();
        self.announce(QueueEvent::Changed);
        Ok(enqueued)
    }

    /// Become the queue's processor, unless a live one holds it.
    ///
    /// # Errors
    /// The lock can't be taken for another reason.
    pub async fn processor(&self) -> Result<Option<Processor>, QueueError> {
        let dir = self.inner.repo.queue_dir();
        let lock = blocking(move || ProcessorLock::acquire(&dir)).await?;
        Ok(lock.map(|lock| Processor {
            queue: self.clone(),
            _lock: lock,
            plan: std::sync::Mutex::default(),
            forest: std::sync::Mutex::default(),
        }))
    }

    /// Apply `edit` to the queue file under its lock, archiving finished
    /// entries past [`Limits::keep_finished`]; remember the result.
    async fn change<T: Send + 'static>(
        &self,
        edit: impl FnOnce(&mut QueueState) -> T + Send + 'static,
    ) -> Result<T, QueueError> {
        let store = self.inner.store.clone();
        let keep = self.inner.limits.keep_finished;
        let (state, result) = blocking(move || store.update_archiving(keep, edit)).await?;
        *self.inner.seen.lock().await = state;
        Ok(result)
    }

    fn announce(&self, event: QueueEvent) {
        // `send` fails only with no one listening, which is fine: the
        // file has the change, and a listener reads it when it comes.
        if self.inner.events.send(event).is_err() {
            tracing::trace!("No one listens to the merge queue's changes");
        }
    }

    fn announce_finished(&self, entries: Vec<MergeEntry>) {
        for entry in entries {
            self.announce(QueueEvent::Finished(Box::new(entry)));
        }
    }
}

/// The one processor of a repo's queue, for as long as it lives.
pub struct Processor {
    queue: MergeQueue,
    _lock: ProcessorLock,
    /// How many entries the next run tries
    plan: std::sync::Mutex<Planner>,
    /// What each leaf of a tree holds ([`crate::tree`])
    forest: std::sync::Mutex<crate::tree::forest::Forest>,
}

impl Processor {
    /// Put back what an earlier processor left running, or fail it once
    /// it was interrupted too often, after clearing the git locks it left
    /// ([`Integrator::clear_stale_locks`]). Returns the entries that failed.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn recover(&self) -> Result<Vec<MergeEntry>, QueueError> {
        self.queue.inner.integrator.clear_stale_locks().await;
        let max = self.queue.inner.limits.max_attempts;
        let failed = self
            .queue
            .change(move |state| state.recover(Utc::now(), max))
            .await?;
        self.queue.announce_finished(failed.clone());
        Ok(failed)
    }

    /// Run the oldest queued entry to its end, on its own. Returns it
    /// finished; `None` when none waits.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn process_next(&self) -> Result<Option<MergeEntry>, QueueError> {
        match self.claim(1).await?.into_iter().next() {
            Some(entry) => self.run_one(entry).await,
            None => Ok(None),
        }
    }

    /// Run the claimed `entry` to its end; returns it as it ended (queued
    /// again when it ran into a hold).
    async fn run_one(&self, entry: MergeEntry) -> Result<Option<MergeEntry>, QueueError> {
        let queue = &self.queue;
        queue.announce(QueueEvent::Changed);
        tracing::info!(entry = %entry.id, branch = %entry.branch, head = %entry.short_head(), "Merging");
        let limit = queue.inner.limits.entry_timeout;
        let outcome =
            match tokio::time::timeout(limit, queue.inner.integrator.integrate(&entry)).await {
                Ok(outcome) => outcome,
                Err(_) => self.timed_out(&entry, limit).await,
            };
        let id = entry.id.clone();
        let held = match &outcome {
            RunOutcome::Held(hold) => Some(hold.clone()),
            _ => None,
        };
        let stages = queue.inner.feed.take_marks(&id);
        let ended = held.is_none();
        let finished = queue
            .change(move |state| {
                if ended {
                    state.set_stages(&id, stages);
                }
                state.finish(&id, outcome, Utc::now())
            })
            .await?;
        let Some(finished) = finished else {
            return Ok(None);
        };
        if let Some(hold) = held {
            self.announce_held(&finished, hold);
            return Ok(Some(finished));
        }
        tracing::info!(entry = %finished.id, status = finished.status.label(), "Merge ended");
        queue.announce_finished(vec![finished.clone()]);
        Ok(Some(finished))
    }

    fn announce_held(&self, entry: &MergeEntry, hold: Hold) {
        tracing::warn!(entry = %entry.id, reason = %hold.reason, "The merge queue holds");
        self.queue.announce(QueueEvent::Held {
            entry: Box::new(entry.clone()),
            hold,
        });
    }

    /// How an entry that ran past `limit` ended: merged when it landed
    /// before it was cut off, else failed.
    async fn timed_out(&self, entry: &MergeEntry, limit: Duration) -> RunOutcome {
        let minutes = limit.as_secs() / 60;
        let integrator = &self.queue.inner.integrator;
        match tokio::time::timeout(LANDED_CHECK, integrator.landed(entry)).await {
            Ok(Some(merged)) => RunOutcome::Merged {
                merged,
                note: format!("landed; the run then passed its {minutes} minute limit"),
                pr: entry.pr.clone(),
            },
            _ => RunOutcome::Failed(format!("took longer than {minutes} minutes").into()),
        }
    }

    /// End a hold that waits for the target to move, once it moved.
    pub async fn release_hold(&self) {
        let queue = &self.queue;
        let held = queue.inner.seen.lock().await.clone();
        if !held.waits_on_target() {
            return;
        }
        let remote = held
            .entries
            .iter()
            .find(|entry| entry.status == crate::entry::MergeStatus::Queued)
            .and_then(|entry| entry.remote.clone());
        let Some(tip) = queue.inner.integrator.target_tip(remote.as_deref()).await else {
            return;
        };
        match queue
            .change(move |state| state.release_hold(&tip, Utc::now()))
            .await
        {
            Ok(true) => {
                tracing::info!("The target moved; the merge queue goes on");
                queue.announce(QueueEvent::Changed);
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "Could not end the merge queue's hold"),
        }
    }

    /// Fail the entries that waited too long since their last push.
    pub async fn expire(&self) {
        let ttl = self.queue.inner.limits.queued_ttl;
        match self
            .queue
            .change(move |state| state.expire(Utc::now(), ttl))
            .await
        {
            Ok(expired) => self.queue.announce_finished(expired),
            Err(error) => tracing::warn!(%error, "Could not expire old merge queue entries"),
        }
    }
}

/// Run blocking file IO off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, QueueError> + Send + 'static,
) -> Result<T, QueueError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| QueueError::Corrupt(format!("queue file task failed: {e}")))?
}

mod access;
mod actions;
mod batch;
mod drain;
mod import;
mod landed;
mod lease;
mod page;
#[cfg(test)]
mod recovery_tests;
mod stop;
mod supervise;
#[cfg(test)]
mod tests;
mod tree;
mod watchdog;

use page::page_of;
pub use page::QueuePage;
