//! One repo's queue files as the copy reads them: the queue file whole,
//! and the history's committed lines.
//!
//! # Invariants
//!
//! - Nothing is written, locked or moved: the queue keeps running from
//!   its files under its own locks. A queue file that doesn't read is
//!   left where it is (the queue moves it aside itself, when it next
//!   loads).
//! - The queue file is replaced by a rename, so a read sees one whole
//!   version of it. The history is read only up to the mark that version
//!   commits (`history.bytes`) and only in whole lines, as the queue's
//!   own readers do, so an append in flight is never read.
//! - Reads are capped ([`MAX_QUEUE`], [`MAX_HISTORY`]); a bigger file is
//!   an error naming it, not a partial copy.

use serde_json::Value;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

/// The queue file in a queue dir (`aura-exec-merge-queue`'s `QUEUE_FILE`).
pub(super) const QUEUE_FILE: &str = "merge-queue.json";
/// The history file next to it (its `HISTORY_FILE`).
pub(super) const HISTORY_FILE: &str = "merge-history.jsonl";
/// Largest queue file read; it holds the live entries and a few finished.
pub(super) const MAX_QUEUE: u64 = 32 * 1024 * 1024;
/// Largest history read.
pub(super) const MAX_HISTORY: u64 = 512 * 1024 * 1024;

/// What one queue dir holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct QueueFiles {
    /// The queue file as stored, when there is one
    pub queue: Option<Vec<u8>>,
    /// The history's committed lines, oldest first, without newlines
    pub history: Vec<Vec<u8>>,
}

/// Read the queue files in `dir`; a dir without them reads empty.
///
/// # Errors
/// A file exists but can't be read, or is over its cap.
pub(super) fn read(dir: &Path) -> Result<QueueFiles, String> {
    let queue = read_capped(&dir.join(QUEUE_FILE), MAX_QUEUE, None)?;
    let mark = queue.as_deref().and_then(committed_bytes);
    let history = read_capped(&dir.join(HISTORY_FILE), MAX_HISTORY, mark)?
        .map(|text| whole_lines(&text))
        .unwrap_or_default();
    Ok(QueueFiles { queue, history })
}

/// How much of the history a queue file commits: its `history.bytes`, 0
/// when it has none yet. `None` when it doesn't read as a queue: then
/// every whole line counts, so nothing archived is left out.
pub(super) fn committed_bytes(queue: &[u8]) -> Option<u64> {
    let value: Value = serde_json::from_slice(queue).ok()?;
    let object = value.as_object()?;
    match object.get("history") {
        None | Some(Value::Null) => Some(0),
        Some(mark) => mark.get("bytes")?.as_u64(),
    }
}

/// The non-empty lines of `text` that end in a newline, without it: a
/// torn last line is not history yet.
pub(super) fn whole_lines(text: &[u8]) -> Vec<Vec<u8>> {
    let end = text
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |at| at + 1);
    text.get(..end)
        .unwrap_or_default()
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

/// `path`'s bytes, at most `upto` of them when given; `None` when there
/// is no such file.
fn read_capped(path: &Path, cap: u64, upto: Option<u64>) -> Result<Option<Vec<u8>>, String> {
    let shown = path.display();
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("opening {shown}: {e}")),
    };
    let len = file
        .metadata()
        .map_err(|e| format!("reading {shown}: {e}"))?
        .len();
    let wanted = upto.map_or(len, |upto| upto.min(len));
    if wanted > cap {
        return Err(format!(
            "{shown} is {wanted} bytes, over the copy's {cap}-byte limit"
        ));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(wanted).unwrap_or(0));
    file.take(wanted)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("reading {shown}: {e}"))?;
    Ok(Some(bytes))
}
