//! Notes in an agent's chat that its record does not hold: the boot
//! consoles of its moves to and from the cloud and of its machine waking,
//! and the errors, warnings and system lines sent to its chat.
//!
//! The record can't take them: a moving or cloud agent's record has its
//! machine as its one writer. So they go to
//! `<data_dir>/sessions/<agent>/notes.jsonl` as they are sent, and a chat
//! rebuilt from the record (on a restart, or on switching to an agent whose
//! chat the UI doesn't hold) has them put back among its messages by time.
//!
//! A boot console is kept as its updates. Its log lines wait in memory and
//! are written, the newest [`KEPT_LOG_LINES`] of them, before its next
//! step changes and when it ends. Progress and waits are about the moment
//! and are not written: the latest of each running step is held in memory
//! with when it came, so a chat rebuilt while its console runs still shows
//! how far each step is and how long it has waited. A console that never
//! ended (the app closed during it) shows as stopped, unless it is still
//! running in this process.

use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_ui::events::{BootHistory, BootUpdate, ChannelCommand, MessageData, MessageRole, MovedTo};
use aura_ui::UiCommand;
use console::OpenConsole;
pub use merge::interleave;
use merge::single;
use moved::{apply_marks, moved_row, MovedMark};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tracing::warn;

/// Name of an agent's notes file in its sessions folder.
const FILE: &str = "notes.jsonl";

/// Log lines of a console kept from one write to the next.
const KEPT_LOG_LINES: usize = 500;

/// Notes put back in a rebuilt chat, the newest.
const MAX_NOTES: usize = 100;

/// Notes a file may hold before it is cut back to the newest
/// [`MAX_NOTES`].
const COMPACT_AFTER: usize = 2 * MAX_NOTES;

/// How a console that never ended is shown once nothing runs it.
const INTERRUPTED: &str = "Stopped: Aura closed before this finished.";

/// One line of a notes file.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    ts_ms: u64,
    #[serde(flatten)]
    note: Note,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Note {
    /// A system line, as the chat shows it
    Notice { text: String },
    /// An update of boot console `id`
    Boot { id: String, update: BootUpdate },
    /// A message the user moved to another channel: a sent one, shown
    /// sent at `sent_at_ms`, or a queued one the chat never showed
    Moved {
        text: String,
        to: MovedTo,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sent_at_ms: Option<u64>,
    },
    /// A command the user typed in the chat's terminal, which was in
    /// `dir` (not kept by older versions)
    Command {
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dir: Option<PathBuf>,
    },
}

/// Where the notes of every agent's chat are kept.
#[derive(Debug)]
pub struct ChatNotes {
    root: PathBuf,
    /// Consoles running in this process, by id. Its lock also keeps
    /// writes to the files one at a time.
    open: Mutex<HashMap<String, OpenConsole>>,
}

impl ChatNotes {
    /// Notes under `<data_dir>/sessions`, beside the session checkpoints.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("sessions"),
            open: Mutex::default(),
        }
    }

    fn file(&self, agent: AgentId) -> PathBuf {
        self.root.join(agent.to_hex()).join(FILE)
    }

    /// Keep what `command`, sent to `agent`'s chat, adds to it, if it is a
    /// note.
    pub fn record(&self, agent: AgentId, command: &UiCommand) {
        self.record_at(agent, command, now_ms());
    }

    /// [`Self::record`], for `command` sent at `ts_ms`.
    fn record_at(&self, agent: AgentId, command: &UiCommand, ts_ms: u64) {
        let mut open = self.open.lock();
        let notes = match command {
            UiCommand::Boot { id, update } => boot_notes(&mut open, id, update, ts_ms),
            UiCommand::Channel(ChannelCommand::Moved { text, at_ms, to }) => vec![Note::Moved {
                text: text.clone(),
                to: to.clone(),
                sent_at_ms: *at_ms,
            }],
            _ => match command.chat_notice() {
                Some(text) => vec![Note::Notice { text }],
                None => return,
            },
        };
        if notes.is_empty() {
            return;
        }
        let entries: Vec<Entry> = notes
            .into_iter()
            .map(|note| Entry { ts_ms, note })
            .collect();
        if let Err(e) = append(&self.file(agent), &entries) {
            warn!(%agent, error = %e, "Failed to keep a chat note");
        }
    }

    /// Keep `command`, typed in `agent`'s terminal in `dir`, among its
    /// notes: the terminal runs it beside the record, which holds no
    /// trace of it.
    pub fn record_command(&self, agent: AgentId, command: &str, dir: &Path) {
        let _open = self.open.lock();
        let entry = Entry {
            ts_ms: now_ms(),
            note: Note::Command {
                command: command.to_string(),
                dir: Some(dir.to_path_buf()),
            },
        };
        if let Err(e) = append(&self.file(agent), &[entry]) {
            warn!(%agent, error = %e, "Failed to keep a typed command");
        }
    }

    /// `agent`'s notes as chat messages, oldest first, the newest
    /// [`MAX_NOTES`] of them.
    #[must_use]
    pub fn chat(&self, agent: AgentId) -> Vec<MessageData> {
        self.read(agent).0
    }

    /// `agent`'s notes as [`Self::chat`] gives them, and apart from them
    /// the marks of the sent messages it moved, which go on messages of
    /// the record.
    fn read(&self, agent: AgentId) -> (Vec<MessageData>, Vec<MovedMark>) {
        let open = self.open.lock();
        let path = self.file(agent);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return (Vec::new(), Vec::new());
        };
        let entries: Vec<Entry> = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let mut folded = fold(&entries);
        if folded.len() > COMPACT_AFTER {
            folded.drain(..folded.len() - MAX_NOTES);
            if let Err(e) = rewrite(&path, &entries, &folded) {
                warn!(%agent, error = %e, "Failed to cut back the chat notes");
            }
        }
        let skip = folded.len().saturating_sub(MAX_NOTES);
        let mut marks = Vec::new();
        let mut messages = Vec::new();
        for note in folded.into_iter().skip(skip) {
            match note.kind {
                FoldedKind::Moved {
                    text,
                    to,
                    sent_at_ms: Some(sent_at_ms),
                } => marks.push(MovedMark {
                    text,
                    to,
                    sent_at_ms,
                }),
                _ => messages.push(note.into_message(&open)),
            }
        }
        (messages, marks)
    }

    /// `history` with `agent`'s notes among it, the newest `limit` kept,
    /// and the marks of the messages it moved on theirs.
    pub(crate) fn merged(
        &self,
        agent: AgentId,
        history: Vec<MessageData>,
        limit: usize,
    ) -> Vec<MessageData> {
        let (messages, marks) = self.read(agent);
        let mut chat = interleave(history, messages, limit);
        apply_marks(&mut chat, marks);
        chat
    }
}

/// What a console's `update`, sent at `ts_ms`, adds to its notes. Log
/// lines wait for the next step or the end; progress and waits are only
/// held while the console runs.
fn boot_notes(
    open: &mut HashMap<String, OpenConsole>,
    id: &str,
    update: &BootUpdate,
    ts_ms: u64,
) -> Vec<Note> {
    let console = open.entry(id.to_string()).or_default();
    console.note_moment(update, ts_ms);
    let boot = |update| Note::Boot {
        id: id.to_string(),
        update,
    };
    match update {
        BootUpdate::Log(lines) => {
            console.keep(lines);
            Vec::new()
        }
        BootUpdate::Progress { .. } | BootUpdate::Waiting { .. } => Vec::new(),
        update => {
            let mut notes: Vec<Note> = console
                .take()
                .map(|lines| boot(BootUpdate::Log(lines)))
                .into_iter()
                .collect();
            notes.push(boot(update.clone()));
            if matches!(update, BootUpdate::End { .. }) {
                open.remove(id);
            }
            notes
        }
    }
}

fn append(path: &Path, entries: &[Entry]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut bytes = Vec::new();
    for entry in entries {
        serde_json::to_writer(&mut bytes, entry)?;
        bytes.push(b'\n');
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(&bytes)
}

/// Write the entries of `kept` alone to `path`, replacing it whole.
fn rewrite(path: &Path, entries: &[Entry], kept: &[Folded]) -> std::io::Result<()> {
    let keep: HashSet<usize> = kept
        .iter()
        .flat_map(|note| note.entries.iter().copied())
        .collect();
    let mut bytes = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        if keep.contains(&at) {
            serde_json::to_writer(&mut bytes, entry)?;
            bytes.push(b'\n');
        }
    }
    let partial = path.with_extension("jsonl.partial");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, path)
}

/// A note of the chat: a notice, or a console with all its updates.
#[derive(Debug)]
struct Folded {
    first_ms: u64,
    last_ms: u64,
    kind: FoldedKind,
    /// Where its entries are in the file
    entries: Vec<usize>,
}

#[derive(Debug)]
enum FoldedKind {
    Notice(String),
    Command(String, Option<PathBuf>),
    Boot {
        id: String,
        updates: Vec<BootUpdate>,
        /// When each of `updates` came
        at_ms: Vec<u64>,
    },
    Moved {
        text: String,
        to: MovedTo,
        sent_at_ms: Option<u64>,
    },
}

/// `entries` as notes, in the order each began.
fn fold(entries: &[Entry]) -> Vec<Folded> {
    let mut folded: Vec<Folded> = Vec::new();
    let mut consoles: HashMap<&str, usize> = HashMap::new();
    for (at, entry) in entries.iter().enumerate() {
        match &entry.note {
            Note::Notice { .. } | Note::Moved { .. } | Note::Command { .. } => {
                if let Some(kind) = single(&entry.note) {
                    folded.push(Folded {
                        first_ms: entry.ts_ms,
                        last_ms: entry.ts_ms,
                        kind,
                        entries: vec![at],
                    });
                }
            }
            Note::Boot { id, update } => {
                let index = *consoles.entry(id).or_insert_with(|| {
                    folded.push(Folded {
                        first_ms: entry.ts_ms,
                        last_ms: entry.ts_ms,
                        kind: FoldedKind::Boot {
                            id: id.clone(),
                            updates: Vec::new(),
                            at_ms: Vec::new(),
                        },
                        entries: Vec::new(),
                    });
                    folded.len() - 1
                });
                let note = &mut folded[index];
                note.last_ms = entry.ts_ms;
                note.entries.push(at);
                if let FoldedKind::Boot { updates, at_ms, .. } = &mut note.kind {
                    updates.push(update.clone());
                    at_ms.push(entry.ts_ms);
                }
            }
        }
    }
    folded
}

impl Folded {
    /// The chat message of this note. A console that never ended goes on
    /// with the lines it has shown since its last write and what its steps
    /// show of the moment while it still runs in this process (`open`),
    /// and shows as stopped otherwise.
    fn into_message(self, open: &HashMap<String, OpenConsole>) -> MessageData {
        let at = Some(self.first_ms);
        match self.kind {
            FoldedKind::Notice(text) => MessageData {
                timestamp_ms: at,
                ..MessageData::new(MessageRole::System, text)
            },
            FoldedKind::Moved { text, to, .. } => moved_row(text, to, self.first_ms),
            // As the record loader shows a command the user ran.
            FoldedKind::Command(command, dir) => MessageData {
                timestamp_ms: at,
                command: Some(command.clone()),
                command_dir: dir,
                ..MessageData::new(MessageRole::User, command)
            },
            FoldedKind::Boot { id, updates, at_ms } => boot_message(
                BootNote {
                    id,
                    updates,
                    at_ms,
                    first_ms: self.first_ms,
                    last_ms: self.last_ms,
                },
                open,
            ),
        }
    }
}

/// A console's note: its updates, when each came, and when the first and
/// last were written.
struct BootNote {
    id: String,
    updates: Vec<BootUpdate>,
    at_ms: Vec<u64>,
    first_ms: u64,
    last_ms: u64,
}

/// The chat message of a console's note; see [`Folded::into_message`].
fn boot_message(note: BootNote, open: &HashMap<String, OpenConsole>) -> MessageData {
    let BootNote {
        id,
        mut updates,
        mut at_ms,
        first_ms,
        last_ms,
    } = note;
    let ended = matches!(updates.last(), Some(BootUpdate::End { .. }));
    let running = open.get(&id).filter(|_| !ended);
    let mut more = |update, ms| {
        updates.push(update);
        at_ms.push(ms);
    };
    match running {
        Some(console) => {
            if let Some(lines) = console.pending() {
                more(BootUpdate::Log(lines), last_ms);
            }
            for (ms, update) in console.moment() {
                more(update, ms);
            }
        }
        None if !ended => more(
            BootUpdate::End {
                ok: false,
                summary: INTERRUPTED.to_string(),
            },
            last_ms,
        ),
        None => {}
    }
    MessageData {
        timestamp_ms: Some(first_ms),
        boot: Some(BootHistory {
            id,
            updates,
            at_ms,
            elapsed_ms: running.is_none().then(|| last_ms.saturating_sub(first_ms)),
        }),
        ..MessageData::new(MessageRole::System, "")
    }
}

/// The notes of this process's session, once [`install`]ed.
static NOTES: OnceLock<ChatNotes> = OnceLock::new();

/// Keep the notes of every agent's chat in `notes` from now on.
pub fn install(notes: ChatNotes) {
    if NOTES.set(notes).is_err() {
        warn!("Chat notes were already being kept");
    }
}

/// `f` of the notes kept, if notes are kept.
fn with_kept<R>(f: impl FnOnce(&ChatNotes) -> R) -> Option<R> {
    if let Some(notes) = test_notes::current() {
        return Some(f(&notes));
    }
    NOTES.get().map(f)
}

/// Keep what `command` adds to `agent`'s chat, if it is a note and notes
/// are kept.
pub(crate) fn record(agent: AgentId, command: &UiCommand) {
    with_kept(|notes| notes.record(agent, command));
}

/// Keep `command`, typed in `agent`'s terminal in `dir`, among its notes
/// when notes are kept.
pub(crate) fn record_command(agent: AgentId, command: &str, dir: &Path) {
    with_kept(|notes| notes.record_command(agent, command, dir));
}

/// `history`, `agent`'s chat rebuilt from its record, with its notes
/// among it when notes are kept.
#[must_use]
pub fn with_notes(agent: AgentId, history: Vec<MessageData>) -> Vec<MessageData> {
    let limit = crate::record_loader::HISTORY_MESSAGE_LIMIT;
    if let Some(notes) = test_notes::current() {
        return notes.merged(agent, history, limit);
    }
    match NOTES.get() {
        Some(notes) => notes.merged(agent, history, limit),
        None => history,
    }
}

mod console;
mod merge;
mod moved;
pub(crate) mod test_notes;
#[cfg(test)]
mod tests;
