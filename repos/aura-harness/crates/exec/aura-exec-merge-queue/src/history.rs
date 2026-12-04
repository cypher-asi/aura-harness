//! A queue's full history: every entry that left the queue file, one JSON
//! line each, oldest first, in `merge-history.jsonl` next to it.
//!
//! ## Invariants
//!
//! - The file only grows, under the queue's state lock
//!   ([`crate::store::QueueStore::update_archiving`]); nothing here ever
//!   shortens or empties it. The queue file's [`HistoryMark`] says how
//!   much of it is committed.
//! - When the file and the mark disagree (a crash between writing the
//!   history and saving the queue file, a queue file moved aside or
//!   restored, a file cut by hand), the file wins: it is kept whole, the
//!   disagreement is logged, and its lines are counted again. Lines past
//!   the mark that are already the entries being archived are not
//!   written again, so a crash leaves no entry twice. A torn last line is
//!   closed with a newline, not cut; readers skip it.
//! - Readers read only up to a mark they took from the queue file, so a
//!   half-written append is never read.
//! - A page costs the same however long the history is: it is read
//!   backwards from the mark, a block at a time.
//!
//! Everything here is blocking file IO; async callers run it on a
//! blocking thread.

use crate::entry::{EntryId, MergeEntry};
use crate::error::QueueError;
use crate::state::HistoryMark;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Name of the history file in the queue directory.
pub const HISTORY_FILE: &str = "merge-history.jsonl";
/// How much of the file a backwards read takes at a time.
const BLOCK: u64 = 64 * 1024;

/// A queue's history file.
#[derive(Debug, Clone)]
pub(crate) struct History {
    path: PathBuf,
}

/// What a history file holds, read from the file itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Committed {
    /// Its whole lines
    pub(crate) mark: HistoryMark,
    /// The highest sequence number of an entry id among them; 0 for none
    pub(crate) highest_seq: u64,
}

/// Just the id of a history line; the rest of the entry isn't decoded.
#[derive(serde::Deserialize)]
struct LineId {
    id: EntryId,
}

impl History {
    /// The history kept in `dir`.
    pub(crate) fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(HISTORY_FILE),
        }
    }

    /// Append `entries` to the end of the file; returns the mark that
    /// commits them too. The file is never shortened: when it doesn't end
    /// where `mark` says, the disagreement is logged and the file kept as
    /// it is (see the module invariants).
    ///
    /// # Errors
    /// The file can't be opened, read or written.
    pub(crate) fn append(
        &self,
        mark: HistoryMark,
        entries: &[MergeEntry],
    ) -> Result<HistoryMark, QueueError> {
        let io = |e| QueueError::io(&self.path, e);
        let mut lines = encode(entries)?;
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&self.path)
            .map_err(io)?;
        let len = file.metadata().map_err(io)?.len();
        let mut committed = mark;
        if len != mark.bytes {
            tracing::warn!(
                path = %self.path.display(),
                queue_says = mark.bytes,
                file_holds = len,
                "The merge history and the queue file disagree; keeping the history and counting its lines again"
            );
            if len > mark.bytes {
                drop_written(&mut file, mark.bytes, &mut lines).map_err(io)?;
            }
            committed = count(&mut file, len).map_err(io)?;
        }
        let mut text = Vec::new();
        let mut count = committed.count;
        if committed.bytes < len {
            // A torn last line is closed, not cut: readers skip it.
            text.push(b'\n');
            count += 1;
        }
        text.extend(lines.iter().flatten());
        file.write_all(&text).map_err(io)?;
        file.sync_all().map_err(io)?;
        Ok(HistoryMark {
            count: count + lines.len() as u64,
            bytes: len + text.len() as u64,
        })
    }

    /// What the file holds, for a queue file that lost its own: its whole
    /// lines as a mark, and the highest entry id among them, so new ids
    /// start past it. No file is no history.
    ///
    /// # Errors
    /// The file exists but can't be read.
    pub(crate) fn committed(&self) -> Result<Committed, QueueError> {
        let io = |e| QueueError::io(&self.path, e);
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Committed::default());
            }
            Err(e) => return Err(io(e)),
        };
        survey(file).map_err(io)
    }

    /// Up to `take` entries of what `mark` commits, newest first, past the
    /// newest `skip`. A line that doesn't read as an entry is skipped
    /// (logged).
    ///
    /// # Errors
    /// The file exists but can't be read.
    pub(crate) fn newest(
        &self,
        mark: HistoryMark,
        skip: u64,
        take: usize,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        self.newest_since(HistoryMark::default(), mark, skip, take)
    }

    /// [`Self::newest`] of the entries after `from` only: the history
    /// shown since its last clear.
    ///
    /// # Errors
    /// The file exists but can't be read.
    pub(crate) fn newest_since(
        &self,
        from: HistoryMark,
        mark: HistoryMark,
        skip: u64,
        take: usize,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        let io = |e| QueueError::io(&self.path, e);
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(e)),
        };
        let end = mark.bytes.min(file.metadata().map_err(io)?.len());
        let mut lines = BackwardLines::new(from.bytes.min(end), end);
        let mut found = Vec::with_capacity(take);
        let mut skipped = 0;
        while found.len() < take {
            let Some(line) = lines.next(&mut file).map_err(io)? else {
                break;
            };
            if skipped < skip {
                skipped += 1;
                continue;
            }
            match serde_json::from_slice::<MergeEntry>(&line) {
                Ok(entry) => found.push(entry),
                Err(error) => {
                    tracing::warn!(path = %self.path.display(), %error, "Skipped an unreadable merge history line");
                }
            }
        }
        Ok(found)
    }
}

/// `entries` as history lines, each ending in a newline.
fn encode(entries: &[MergeEntry]) -> Result<Vec<Vec<u8>>, QueueError> {
    entries
        .iter()
        .map(|entry| {
            let mut line = serde_json::to_vec(entry)
                .map_err(|e| QueueError::Corrupt(format!("encoding a history entry: {e}")))?;
            line.push(b'\n');
            Ok(line)
        })
        .collect()
}

/// Take out of `lines` each one the file already holds past `from`: an
/// archive whose queue file was never saved wrote them, and the queue
/// file still has their entries.
fn drop_written(file: &mut File, from: u64, lines: &mut Vec<Vec<u8>>) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(from))?;
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    while !lines.is_empty() {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if let Some(at) = lines.iter().position(|wanted| *wanted == line) {
            lines.remove(at);
        }
    }
    Ok(())
}

/// The whole lines of `file` and the highest id among them. A line whose
/// id doesn't read still counts as a line.
fn survey(file: File) -> std::io::Result<Committed> {
    let mut reader = BufReader::new(file);
    let mut committed = Committed::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)? as u64;
        if read == 0 || line.last() != Some(&b'\n') {
            return Ok(committed);
        }
        committed.mark.count += 1;
        committed.mark.bytes += read;
        let seq = serde_json::from_slice::<LineId>(&line)
            .ok()
            .and_then(|line| line.id.seq());
        committed.highest_seq = committed.highest_seq.max(seq.unwrap_or(0));
    }
}

/// The whole lines of the first `len` bytes of `file`, as a mark.
fn count(file: &mut File, len: u64) -> std::io::Result<HistoryMark> {
    file.seek(SeekFrom::Start(0))?;
    let mut reader = BufReader::new(file.take(len));
    let mut mark = HistoryMark::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line)? as u64;
        if read == 0 || line.last() != Some(&b'\n') {
            return Ok(mark);
        }
        mark.count += 1;
        mark.bytes += read;
    }
}

/// The lines of a file between `start` and `end`, last first, read a
/// block at a time.
pub(crate) struct BackwardLines {
    /// Where reading stops
    start: u64,
    /// Where the bytes not yet read end
    pos: u64,
    /// Read bytes not yet split off, from `pos`
    buffer: Vec<u8>,
}

impl BackwardLines {
    pub(crate) fn new(start: u64, end: u64) -> Self {
        Self {
            start,
            pos: end,
            buffer: Vec::new(),
        }
    }

    /// The line before the last one returned, without its newline;
    /// empty lines are passed over.
    pub(crate) fn next(&mut self, file: &mut File) -> std::io::Result<Option<Vec<u8>>> {
        loop {
            if let Some(at) = self.buffer.iter().rposition(|&b| b == b'\n') {
                let line = self.buffer.split_off(at + 1);
                self.buffer.pop();
                if !line.is_empty() {
                    return Ok(Some(line));
                }
                continue;
            }
            if self.pos <= self.start {
                let line = std::mem::take(&mut self.buffer);
                return Ok((!line.is_empty()).then_some(line));
            }
            let start = self.pos.saturating_sub(BLOCK).max(self.start);
            let mut block = vec![0; usize::try_from(self.pos - start).unwrap_or(0)];
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut block)?;
            block.append(&mut self.buffer);
            self.buffer = block;
            self.pos = start;
        }
    }
}

#[cfg(test)]
mod tests;
