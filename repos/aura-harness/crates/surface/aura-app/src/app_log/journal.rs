//! The boot journal, `AURA_HOME/logs/boots.jsonl`: a JSON record a line
//! for each cloud machine boot this app showed, written as it begins and
//! as it ends (the boot consoles of `event_loop/cloud/boot.rs`). Every
//! turn fills [`super::log_path`]'s log within hours; this one keeps
//! boots only, so they can be compared across days, launches and
//! channels. `docs/boot-logs.md` describes the records.
//!
//! # Invariant
//!
//! As for the app's log: the journal never grows past [`MAX_BYTES`]
//! (`boots.jsonl.1` and up to [`KEEP`] keep the older records), writing
//! never fails the app, and every line is masked first ([`super::mask`]).

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;
#[cfg(test)]
use serde_json::Value;

use super::Rotating;

/// Largest the journal grows before it rotates.
pub(crate) const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// Rotated journals kept beside the current one.
pub(crate) const KEEP: usize = 4;

/// A rotating file of JSON lines.
pub(super) struct Journal(Mutex<Rotating>);

impl Journal {
    /// The journal at `path`, opened to append, keeping [`KEEP`] rotated
    /// files.
    fn open(path: PathBuf) -> io::Result<Self> {
        Self::open_keeping(path, KEEP)
    }

    /// The journal at `path`, opened to append, keeping `keep` rotated
    /// files of [`MAX_BYTES`] each.
    pub(super) fn open_keeping(path: PathBuf, keep: usize) -> io::Result<Self> {
        Self::open_limited(path, MAX_BYTES, keep)
    }

    /// The journal at `path`, opened to append, keeping `keep` rotated
    /// files of `limit` bytes each.
    pub(super) fn open_limited(path: PathBuf, limit: u64, keep: usize) -> io::Result<Self> {
        Ok(Self(Mutex::new(Rotating::open(path, limit, keep)?)))
    }

    /// Append `line`, a record, masked; one that can't be written is
    /// dropped.
    pub(super) fn append(&self, line: &str) {
        let line = format!("{}\n", super::mask::mask(line));
        if let Ok(mut file) = self.0.lock() {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// The journal of this run, once [`open`]ed.
static BOOTS: OnceLock<Journal> = OnceLock::new();

/// When this run of the app began, as its records say.
static LAUNCHED: OnceLock<String> = OnceLock::new();

/// When this run of the app began: when it opened its journal, or when
/// it first asked, without one.
pub(crate) fn launched_at() -> &'static str {
    LAUNCHED.get_or_init(|| chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// Write boot records to the journal in `home`, the resolved `AURA_HOME`,
/// from now on. A journal that can't be opened is skipped (logged).
pub(crate) fn open(home: &Path) {
    launched_at();
    let path = aura_config::boot_journal_path(home);
    match Journal::open(path.clone()) {
        Ok(journal) => {
            let _ = BOOTS.set(journal);
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "the boot journal can't be written");
        }
    }
}

/// Append `record` to the boot journal as one line of JSON, its fields in
/// the order it has them, when a journal is open.
pub(crate) fn write(record: &impl Serialize) {
    let Ok(line) = serde_json::to_string(record) else {
        return;
    };
    #[cfg(test)]
    if let Ok(value) = serde_json::from_str(&line) {
        written_records()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(value);
    }
    if let Some(journal) = BOOTS.get() {
        journal.append(&line);
    }
}

/// Every record [`write`] was handed in this test run.
#[cfg(test)]
fn written_records() -> &'static Mutex<Vec<Value>> {
    static WRITTEN: OnceLock<Mutex<Vec<Value>>> = OnceLock::new();
    WRITTEN.get_or_init(Mutex::default)
}

/// The records [`write`] was handed for boot `boot`, in order.
#[cfg(test)]
pub(crate) fn written(boot: &str) -> Vec<Value> {
    written_records()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .filter(|record| record["boot"] == boot)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_record_is_one_masked_line_appended_to_the_file() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = aura_config::boot_journal_path(dir.path());
        let journal = Journal::open(path.clone()).expect("the journal opens");
        journal.append(&json!({"boot": "boot-1", "event": "begin"}).to_string());
        let end = json!({
            "boot": "boot-1",
            "event": "end",
            "summary": "failed with key sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUV"
        });
        journal.append(&end.to_string());
        let written = std::fs::read_to_string(&path).expect("the journal reads");
        let lines: Vec<Value> = written
            .lines()
            .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}")))
            .collect();
        assert_eq!(lines.len(), 2, "{written}");
        assert_eq!(lines[0]["event"], "begin");
        assert_eq!(lines[1]["event"], "end");
        assert!(!written.contains("sk-ant-api03"), "{written}");
        assert!(written.contains("[redacted]"), "{written}");
        assert_eq!(path, dir.path().join("logs/boots.jsonl"));
    }
}
