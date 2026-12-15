//! Render Network transfers: uploading a scene archive and downloading a
//! job's frames (phase R2 of `docs/render-network-and-vault.md`).
//!
//! Shared by the hub, for local agents, and by a cloud node, for its own
//! agent (R4). A transfer can't fit a tool call's time, so a tool checks
//! its arguments, starts the transfer in the background and returns its
//! id; [`Transfers`] keeps where each one is, and tells a
//! [`TransferNotifier`] when it ends.
//!
//! # Invariants
//!
//! - At most [`TransferCaps::per_agent`] transfers run per agent and
//!   [`TransferCaps::total`] in all; a transfer over either is refused
//!   before anything is asked of Render.
//! - The table is in memory: a restart forgets transfers. A download
//!   started again skips frames already on disk, so it resumes.
//! - A transfer whose task stops without saying how it ended (dropped,
//!   panicked) is marked failed, never left running.

mod archive;
mod disk;
mod handle;
mod limits;
mod mover;
mod paths;
mod plan;
mod run;

pub use archive::{inspect, testing as zip_testing, Archive};
pub use disk::{check_room, FixedSpace, FreeSpace, SystemDisk};
pub use handle::TransferHandle;
pub use limits::{TransferLimits, TransferTimes, GB, RENDER_MAX_UPLOAD_BYTES};
pub use mover::{part_path, ByteMover, HttpMover, MemoryMover, MoveError};
pub use paths::{renders_dir, upload_path, RENDERS_DIR};
pub use plan::{
    check_output_name, ArchiveKind, DownloadPlan, OutputFile, PartReceipt, UploadPart, UploadPlan,
    UploadRequest, MAX_PART_BYTES,
};
pub use run::{is_there, run_download, run_upload, DownloadSummary, TransferError};

use serde::Serialize;
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// Finished transfers kept for `transfer_status`.
const KEEP_FINISHED: usize = 50;

/// Bytes and files moved so far, shared with the task moving them.
#[derive(Debug, Default)]
pub struct Progress {
    bytes: AtomicU64,
    files: AtomicU32,
}

impl Progress {
    /// Count `n` more bytes.
    pub fn add_bytes(&self, n: u64) {
        self.bytes.fetch_add(n, Ordering::Relaxed);
    }

    /// Take back `n` bytes counted by an attempt that failed.
    pub fn take_back(&self, n: u64) {
        // Never below zero.
        let mut now = self.bytes.load(Ordering::Relaxed);
        loop {
            let next = now.saturating_sub(n);
            match self
                .bytes
                .compare_exchange_weak(now, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return,
                Err(seen) => now = seen,
            }
        }
    }

    /// Count one more part or file done.
    pub fn file_done(&self) {
        self.files.fetch_add(1, Ordering::Relaxed);
    }

    /// Bytes so far.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// Parts or files done so far.
    #[must_use]
    pub fn files(&self) -> u32 {
        self.files.load(Ordering::Relaxed)
    }
}

/// Which way a transfer goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferKind {
    /// A scene archive to Render
    Upload,
    /// A job's frames into the workspace
    Download,
}

/// Where a transfer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    /// Moving bytes
    Running,
    /// Finished
    Done,
    /// Stopped by an error
    Failed,
}

/// A transfer as `transfer_status` shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TransferView {
    /// Its id
    pub id: String,
    /// Upload or download
    pub kind: TransferKind,
    /// Where it is
    pub state: TransferState,
    /// What it moves: the file, or the job
    pub what: String,
    /// Bytes moved so far
    pub bytes_done: u64,
    /// Bytes in all, when known
    pub bytes_total: Option<u64>,
    /// Parts or files done
    pub parts_done: u32,
    /// Parts or files in all, when known
    pub parts_total: Option<u32>,
    /// Seconds it has run, or ran
    pub seconds: u64,
    /// How it ended, once it did
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// What it made, once done (the scene, the download's counts)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
}

/// A transfer that ended, for the [`TransferNotifier`].
#[derive(Debug, Clone, PartialEq)]
pub struct TransferEnd {
    /// Its id
    pub id: String,
    /// The agent that started it (hex id)
    pub agent: String,
    /// Upload or download
    pub kind: TransferKind,
    /// Whether it finished
    pub ok: bool,
    /// How it ended, one line
    pub summary: String,
}

/// Told when a transfer ends: the app turns it into a line in the
/// agent's inbox.
pub trait TransferNotifier: Send + Sync {
    /// `end` happened. Must not block.
    fn ended(&self, end: &TransferEnd);
}

/// How many transfers may run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferCaps {
    /// Per agent
    pub per_agent: usize,
    /// In all
    pub total: usize,
}

impl Default for TransferCaps {
    fn default() -> Self {
        Self {
            per_agent: 2,
            total: 4,
        }
    }
}

/// What [`Transfers`] moves bytes with.
pub struct TransferParts {
    /// Sends parts and fetches files
    pub mover: Arc<dyn ByteMover>,
    /// Tells free disk space
    pub disk: Arc<dyn FreeSpace>,
    /// Time limits
    pub times: TransferTimes,
    /// Caps
    pub caps: TransferCaps,
}

pub(super) struct Entry {
    pub(super) id: String,
    agent: String,
    kind: TransferKind,
    what: String,
    bytes_total: Option<u64>,
    parts_total: Option<u32>,
    progress: Arc<Progress>,
    pub(super) started: Instant,
    ended: Option<Ended>,
}

pub(super) struct Ended {
    pub(super) ok: bool,
    pub(super) summary: String,
    pub(super) result: Option<serde_json::Value>,
    pub(super) seconds: u64,
}

impl Entry {
    fn view(&self) -> TransferView {
        let (state, seconds) = match &self.ended {
            None => (TransferState::Running, self.started.elapsed().as_secs()),
            Some(ended) if ended.ok => (TransferState::Done, ended.seconds),
            Some(ended) => (TransferState::Failed, ended.seconds),
        };
        TransferView {
            id: self.id.clone(),
            kind: self.kind,
            state,
            what: self.what.clone(),
            bytes_done: self.progress.bytes(),
            bytes_total: self.bytes_total,
            parts_done: self.progress.files(),
            parts_total: self.parts_total,
            seconds,
            summary: self.ended.as_ref().map(|e| e.summary.clone()),
            result: self.ended.as_ref().and_then(|e| e.result.clone()),
        }
    }
}

#[derive(Default)]
pub(super) struct Table {
    pub(super) entries: Vec<Entry>,
    next: u64,
}

/// The transfers of one process.
pub struct Transfers {
    parts: TransferParts,
    table: Mutex<Table>,
    notifier: Mutex<Option<Arc<dyn TransferNotifier>>>,
}

impl fmt::Debug for Transfers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transfers")
            .field("caps", &self.parts.caps)
            .field("entries", &self.table().entries.len())
            .finish_non_exhaustive()
    }
}

impl Transfers {
    /// Transfers over HTTP through `http`, on this machine's disks, with
    /// the design's times and caps.
    #[must_use]
    pub fn new(http: reqwest::Client) -> Self {
        Self::with_parts(TransferParts {
            mover: Arc::new(HttpMover::new(http)),
            disk: Arc::new(SystemDisk),
            times: TransferTimes::default(),
            caps: TransferCaps::default(),
        })
    }

    /// Transfers with `parts`: tests give a [`MemoryMover`].
    #[must_use]
    pub fn with_parts(parts: TransferParts) -> Self {
        Self {
            parts,
            table: Mutex::default(),
            notifier: Mutex::default(),
        }
    }

    /// Tell `notifier` when a transfer ends, from now on.
    pub fn set_notifier(&self, notifier: Arc<dyn TransferNotifier>) {
        *lock(&self.notifier) = Some(notifier);
    }

    /// The mover.
    #[must_use]
    pub fn mover(&self) -> &dyn ByteMover {
        self.parts.mover.as_ref()
    }

    /// The disk.
    #[must_use]
    pub fn disk(&self) -> Arc<dyn FreeSpace> {
        Arc::clone(&self.parts.disk)
    }

    /// The time limits.
    #[must_use]
    pub const fn times(&self) -> &TransferTimes {
        &self.parts.times
    }

    pub(super) fn table(&self) -> MutexGuard<'_, Table> {
        lock(&self.table)
    }

    /// Start a transfer for `agent`, if the caps allow one more.
    ///
    /// # Errors
    /// Which cap is reached.
    pub fn begin(
        self: &Arc<Self>,
        agent: &str,
        kind: TransferKind,
        what: &str,
        totals: (Option<u64>, Option<u32>),
    ) -> Result<TransferHandle, String> {
        let mut table = self.table();
        let running = || table.entries.iter().filter(|e| e.ended.is_none());
        let caps = self.parts.caps;
        if running().filter(|e| e.agent == agent).count() >= caps.per_agent {
            return Err(format!(
                "{} transfers are already running for this agent; wait for one to end \
                 (render_network_transfer_status)",
                caps.per_agent
            ));
        }
        if running().count() >= caps.total {
            return Err(format!(
                "{} transfers are already running on this machine; wait for one to end",
                caps.total
            ));
        }
        table.next += 1;
        let id = format!("tr-{}", table.next);
        let progress = Arc::new(Progress::default());
        table.entries.push(Entry {
            id: id.clone(),
            agent: agent.to_string(),
            kind,
            what: what.to_string(),
            bytes_total: totals.0,
            parts_total: totals.1,
            progress: Arc::clone(&progress),
            started: Instant::now(),
            ended: None,
        });
        Ok(TransferHandle::new(Arc::clone(self), id, progress))
    }

    /// `agent`'s transfers, newest first.
    #[must_use]
    pub fn of_agent(&self, agent: &str) -> Vec<TransferView> {
        let table = self.table();
        let mut views: Vec<TransferView> = table
            .entries
            .iter()
            .filter(|e| e.agent == agent)
            .map(Entry::view)
            .collect();
        views.reverse();
        views
    }

    pub(super) fn end(&self, id: &str, ended: Option<Ended>) {
        let end = {
            let mut table = self.table();
            let Some(at) = table.entries.iter().position(|e| e.id == id) else {
                return;
            };
            let Some(ended) = ended else {
                table.entries.remove(at);
                return;
            };
            let entry = &mut table.entries[at];
            let end = TransferEnd {
                id: entry.id.clone(),
                agent: entry.agent.clone(),
                kind: entry.kind,
                ok: ended.ok,
                summary: ended.summary.clone(),
            };
            entry.ended = Some(ended);
            forget_old(&mut table.entries);
            end
        };
        tracing::info!(transfer = %end.id, agent = %end.agent, ok = end.ok, "Render transfer ended");
        let notifier = lock(&self.notifier).clone();
        if let Some(notifier) = notifier {
            notifier.ended(&end);
        }
    }
}

/// Drop the oldest finished entries past [`KEEP_FINISHED`].
fn forget_old(entries: &mut Vec<Entry>) {
    let mut finished = entries.iter().filter(|e| e.ended.is_some()).count();
    entries.retain(|entry| {
        if entry.ended.is_some() && finished > KEEP_FINISHED {
            finished -= 1;
            false
        } else {
            true
        }
    });
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
