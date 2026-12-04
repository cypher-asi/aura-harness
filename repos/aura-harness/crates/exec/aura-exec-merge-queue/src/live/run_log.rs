//! Each run's whole output, kept on disk: one file per entry and attempt
//! under the queue's work folder (`<work>/logs/<entry>-<attempt>.log`),
//! for the merge runner's panel and anyone who wants the full log.
//!
//! The feed writes it as the run goes ([`super::Feed::begin`] and on): a
//! header, each step, the integrator's own lines and the check's raw
//! output as the log tail reads it. A run of a batch writes the same to
//! each entry's file.
//!
//! ## Invariants
//!
//! - Writing never fails the run: a log that can't be written is skipped,
//!   with a debug line.
//! - At most [`KEEP`] files stay; a new run removes the oldest.

use crate::entry::EntryId;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Run logs kept, newest first.
pub const KEEP: usize = 30;
/// Most bytes one read returns.
pub const READ_MAX: u64 = 1024 * 1024;

/// Where a queue keeps its runs' logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLogs {
    dir: PathBuf,
}

/// A read of a run's log: `POST /v1/queue/log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogQuery {
    /// The entry
    pub id: EntryId,
    /// Its branch and head, which a runner finds its own copy of the
    /// entry by when its id differs from the hub's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<(String, String)>,
    /// Its attempt; the newest when `None`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
    /// The byte to read from
    #[serde(default)]
    pub from: u64,
}

/// Part of a run's log.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogChunk {
    /// The attempt it is of
    pub attempt: u32,
    /// The byte it starts at
    pub from: u64,
    /// The text, invalid UTF-8 replaced
    pub text: String,
    /// The byte after it: where the next read starts
    pub next: u64,
    /// The file's length when read; more than `next` when the read was cut
    pub len: u64,
    /// Where the file is, on the machine that ran it
    pub path: String,
}

impl RunLogs {
    /// The logs in `dir`.
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The log of entry `id`'s attempt `attempt`.
    #[must_use]
    pub fn path(&self, id: &EntryId, attempt: u32) -> PathBuf {
        self.dir.join(format!("{}-{attempt}.log", id.as_str()))
    }

    /// Start the logs of `runs` (entry, attempt) with `header`, removing
    /// the oldest past [`KEEP`].
    pub(crate) fn begin(&self, runs: &[(EntryId, u32)], header: &str) {
        if let Err(error) = std::fs::create_dir_all(&self.dir) {
            tracing::debug!(%error, dir = %self.dir.display(), "No run log folder");
            return;
        }
        self.append(runs, header.as_bytes());
        self.prune();
    }

    /// Add `bytes` to the logs of `runs`.
    pub(crate) fn append(&self, runs: &[(EntryId, u32)], bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        for (id, attempt) in runs {
            let path = self.path(id, *attempt);
            let written = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .and_then(|mut file| file.write_all(bytes));
            if let Err(error) = written {
                tracing::debug!(%error, path = %path.display(), "Skipped a run log write");
            }
        }
    }

    fn prune(&self) {
        let mut logs = logs_in(&self.dir);
        if logs.len() <= KEEP {
            return;
        }
        logs.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
        for (path, _) in logs.into_iter().skip(KEEP) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The newest attempt of entry `id` with a log.
    #[must_use]
    pub fn newest_attempt(&self, id: &EntryId) -> Option<u32> {
        let prefix = format!("{}-", id.as_str());
        logs_in(&self.dir)
            .into_iter()
            .filter_map(|(path, _)| {
                let name = path.file_stem()?.to_str()?.to_string();
                name.strip_prefix(&prefix)?.parse::<u32>().ok()
            })
            .max()
    }

    /// What `query` asks of the logs, at most [`READ_MAX`] bytes; `None`
    /// when there is no such log.
    pub async fn read(&self, query: &LogQuery) -> Option<LogChunk> {
        let attempt = match query.attempt {
            Some(attempt) => attempt,
            None => self.newest_attempt(&query.id)?,
        };
        let path = self.path(&query.id, attempt);
        let from = query.from;
        let read = tokio::task::spawn_blocking(move || read_at(&path, from)).await;
        let (bytes, len, path) = read.ok()??;
        let next = from + bytes.len() as u64;
        Some(LogChunk {
            attempt,
            from,
            text: String::from_utf8_lossy(&bytes).into_owned(),
            next,
            len,
            path,
        })
    }
}

fn read_at(path: &Path, from: u64) -> Option<(Vec<u8>, u64, String)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let from = from.min(len);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(READ_MAX).read_to_end(&mut bytes).ok()?;
    // A cut read ends on a whole line, so no character or line is split.
    if from + (bytes.len() as u64) < len {
        if let Some(end) = bytes.iter().rposition(|b| *b == b'\n') {
            bytes.truncate(end + 1);
        }
    }
    Some((bytes, len, path.display().to_string()))
}

fn logs_in(dir: &Path) -> Vec<(PathBuf, std::time::SystemTime)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "log"))
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((entry.path(), modified))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(id: &str, attempt: u32) -> Vec<(EntryId, u32)> {
        vec![(EntryId::new(id), attempt)]
    }

    #[tokio::test]
    async fn a_run_s_log_reads_back_from_any_byte_and_names_its_newest_attempt() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let logs = RunLogs::new(dir.path().join("logs"));
        logs.begin(&runs("q3", 1), "── q3 attempt 1\n");
        logs.begin(&runs("q3", 2), "── q3 attempt 2\n");
        logs.append(&runs("q3", 2), b"test a ... ok\n");

        let id = EntryId::new("q3");
        assert_eq!(logs.newest_attempt(&id), Some(2));
        let whole = logs
            .read(&LogQuery {
                id: id.clone(),
                attempt: None,
                from: 0,
                entry: None,
            })
            .await;
        let whole = whole.unwrap_or_else(|| panic!("no log"));
        assert_eq!(whole.attempt, 2);
        assert_eq!(whole.text, "── q3 attempt 2\ntest a ... ok\n");
        assert_eq!(whole.next, whole.len);

        let more = LogQuery {
            id: id.clone(),
            attempt: Some(2),
            from: whole.next,
            entry: None,
        };
        logs.append(&runs("q3", 2), b"test b ... ok\n");
        let rest = logs.read(&more).await.unwrap_or_else(|| panic!("no log"));
        assert_eq!(rest.text, "test b ... ok\n");

        let missing = LogQuery {
            id: EntryId::new("q9"),
            attempt: None,
            from: 0,
            entry: None,
        };
        assert_eq!(logs.read(&missing).await, None);
    }

    #[test]
    fn only_the_newest_logs_are_kept() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let logs = RunLogs::new(dir.path().to_path_buf());
        for n in 0..=KEEP {
            logs.begin(&runs(&format!("q{n}"), 1), "──\n");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(logs_in(dir.path()).len(), KEEP);
        assert!(!logs.path(&EntryId::new("q0"), 1).exists());
    }
}
