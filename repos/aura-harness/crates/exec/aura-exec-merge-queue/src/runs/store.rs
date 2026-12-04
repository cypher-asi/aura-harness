//! `merge-runs.jsonl`: every run of a queue, one JSON line each, oldest
//! first, in the queue dir next to the queue file and its history.
//!
//! ## Invariants
//!
//! - Every write (an append, a mirror, a trim) holds the OS lock on
//!   `merge-runs.lock`, so two processes sharing a queue dir never
//!   interleave lines, and is synced before the lock goes.
//! - The file is bounded: once it passes [`TRIM_AT`] it is rewritten to
//!   its newest whole lines within [`TRIM_TO`], through a temp file and
//!   a rename, so a crash leaves the old file or the new one.
//! - A torn last line (a crash mid-append) is closed with a newline
//!   before the next append, and readers skip any line that doesn't read.
//! - Reads go backwards from the end, a block at a time: the newest runs
//!   cost the same however long the file is.
//! - An own run's `seq` is the newest own run's plus one, read from the
//!   file, so it survives restarts. A mirrored copy keeps its runner's
//!   `seq` and names the runner in `by`.
//!
//! Everything here is blocking file IO; async callers run it on a
//! blocking thread.

use super::RunRecord;
use crate::error::QueueError;
use crate::history::BackwardLines;
use crate::lock::FileLock;
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Name of the run record in the queue directory.
pub const RUNS_FILE: &str = "merge-runs.jsonl";
/// The lock every write holds.
const RUNS_LOCK: &str = "merge-runs.lock";
/// Size past which the file is trimmed.
const TRIM_AT: u64 = 8 * 1024 * 1024;
/// Size a trim keeps, of the newest whole lines.
const TRIM_TO: u64 = 4 * 1024 * 1024;
/// Newest lines a mirror compares its records with.
const MIRROR_WINDOW: usize = 200;
/// Longest a write waits for another's lock.
const LOCK_WAIT: Duration = Duration::from_secs(10);

/// A queue's run record.
#[derive(Debug, Clone)]
pub(crate) struct RunStore {
    path: PathBuf,
    lock: PathBuf,
    trim_at: u64,
    trim_to: u64,
}

/// Just who ran a line's run and its number; the rest isn't decoded.
#[derive(serde::Deserialize)]
struct LineSeq {
    #[serde(default)]
    seq: u64,
    #[serde(default)]
    by: Option<String>,
}

impl RunStore {
    /// The run record kept in `dir`.
    pub(crate) fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(RUNS_FILE),
            lock: dir.join(RUNS_LOCK),
            trim_at: TRIM_AT,
            trim_to: TRIM_TO,
        }
    }

    /// This store, trimmed past `at` bytes to `to`: for the tests.
    #[cfg(test)]
    pub(crate) fn with_limits(mut self, at: u64, to: u64) -> Self {
        self.trim_at = at;
        self.trim_to = to;
        self
    }

    /// Append `record` as an own run, numbered after the newest own run;
    /// returns it numbered.
    ///
    /// # Errors
    /// The file or its lock can't be opened, read or written.
    pub(crate) fn append(&self, mut record: RunRecord) -> Result<RunRecord, QueueError> {
        let _lock = self.locked()?;
        record.by = None;
        record.seq = self.newest_own_seq()? + 1;
        self.write(std::slice::from_ref(&record))?;
        Ok(record)
    }

    /// Append each of `records` (newest first, as a runner sends them)
    /// not among the newest lines already, oldest first, each naming
    /// `owner` as who ran it unless it names one. Returns how many it
    /// appended.
    ///
    /// # Errors
    /// The file or its lock can't be opened, read or written.
    pub(crate) fn mirror(&self, records: &[RunRecord], owner: &str) -> Result<usize, QueueError> {
        if records.is_empty() {
            return Ok(0);
        }
        let _lock = self.locked()?;
        let known: HashSet<_> = self
            .newest(MIRROR_WINDOW)?
            .iter()
            .map(RunRecord::key)
            .collect();
        let fresh: Vec<RunRecord> = records
            .iter()
            .rev()
            .map(|record| {
                let mut record = record.clone();
                if record.by.is_none() {
                    record.by = Some(owner.to_string());
                }
                record
            })
            .filter(|record| !known.contains(&record.key()))
            .collect();
        if !fresh.is_empty() {
            self.write(&fresh)?;
        }
        Ok(fresh.len())
    }

    /// Up to `take` runs, newest first. A line that doesn't read is
    /// skipped.
    ///
    /// # Errors
    /// The file exists but can't be read.
    pub(crate) fn newest(&self, take: usize) -> Result<Vec<RunRecord>, QueueError> {
        let mut found = Vec::with_capacity(take.min(MIRROR_WINDOW));
        self.backwards(|line| {
            if let Ok(record) = serde_json::from_slice::<RunRecord>(line) {
                found.push(record);
            }
            found.len() < take
        })?;
        Ok(found)
    }

    /// The newest own run's `seq`; 0 with none.
    fn newest_own_seq(&self) -> Result<u64, QueueError> {
        let mut seq = 0;
        self.backwards(|line| match serde_json::from_slice::<LineSeq>(line) {
            Ok(read) if read.by.is_none() => {
                seq = read.seq;
                false
            }
            _ => true,
        })?;
        Ok(seq)
    }

    /// Hand each line to `go`, last first, while it says to go on.
    fn backwards(&self, mut go: impl FnMut(&[u8]) -> bool) -> Result<(), QueueError> {
        let io = |e| QueueError::io(&self.path, e);
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io(e)),
        };
        let end = file.metadata().map_err(io)?.len();
        let mut lines = BackwardLines::new(0, end);
        while let Some(line) = lines.next(&mut file).map_err(io)? {
            if !go(&line) {
                break;
            }
        }
        Ok(())
    }

    fn locked(&self) -> Result<FileLock, QueueError> {
        FileLock::exclusive(&self.lock, LOCK_WAIT)
    }

    /// Append `records` under the lock already held, then trim.
    fn write(&self, records: &[RunRecord]) -> Result<(), QueueError> {
        let io = |e| QueueError::io(&self.path, e);
        let mut text = Vec::new();
        for record in records {
            let line = serde_json::to_vec(record)
                .map_err(|e| QueueError::Corrupt(format!("encoding a run record: {e}")))?;
            text.extend(line);
            text.push(b'\n');
        }
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&self.path)
            .map_err(io)?;
        if !ends_whole(&mut file).map_err(io)? {
            // A torn last line is closed, not cut: readers skip it.
            text.insert(0, b'\n');
        }
        file.write_all(&text).map_err(io)?;
        file.sync_all().map_err(io)?;
        let len = file.metadata().map_err(io)?.len();
        drop(file);
        if len > self.trim_at {
            self.trim(len).map_err(io)?;
        }
        Ok(())
    }

    /// Rewrite the file of `len` bytes to its newest whole lines within
    /// `trim_to`, through a temp file and a rename.
    fn trim(&self, len: u64) -> std::io::Result<()> {
        let mut file = File::open(&self.path)?;
        let from = len.saturating_sub(self.trim_to);
        file.seek(SeekFrom::Start(from))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        // Keep whole lines only: start after the first newline, unless
        // the cut falls at a line's start.
        let starts_whole = from == 0 || {
            let mut before = [0u8; 1];
            file.seek(SeekFrom::Start(from - 1))?;
            file.read_exact(&mut before)?;
            before[0] == b'\n'
        };
        let keep = if starts_whole {
            &tail[..]
        } else {
            match tail.iter().position(|&b| b == b'\n') {
                Some(at) => tail.get(at + 1..).unwrap_or_default(),
                None => &[],
            }
        };
        let temp = self.path.with_extension("jsonl.tmp");
        let mut out = File::create(&temp)?;
        out.write_all(keep)?;
        out.sync_all()?;
        drop(out);
        std::fs::rename(&temp, &self.path)?;
        tracing::info!(
            path = %self.path.display(),
            was = len,
            kept = keep.len(),
            "Trimmed the merge queue's run record to its newest runs"
        );
        Ok(())
    }
}

/// Whether `file` is empty or ends with a newline.
fn ends_whole(file: &mut File) -> std::io::Result<bool> {
    let len = file.metadata()?.len();
    if len == 0 {
        return Ok(true);
    }
    let mut last = [0u8; 1];
    file.seek(SeekFrom::Start(len - 1))?;
    file.read_exact(&mut last)?;
    Ok(last[0] == b'\n')
}

#[cfg(test)]
mod tests;
