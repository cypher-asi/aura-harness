//! The sidekick's tools, served by the Notes service: `read_note`,
//! `search_notes` and `edit_note` (`aura_exec_tools::notes`). A call
//! comes in on the service's channel with a way to answer, so it reads
//! and changes the live text the editor shares, in order with the
//! editor's own edits.

use super::service::Service;
use super::{Input, NotesHandle};
use aura_core_notes::edit_ops::{plan, EditOp};
use aura_core_notes::limits::EDIT_LIMIT_BYTES;
use aura_core_notes::{FileBody, NoteRef};
use aura_core_types::AgentId;
use aura_exec_tools::notes::NoteKeeper;
use aura_store_notes::files::open;
use aura_store_notes::revisions::RevisionReason;
use aura_store_notes::tree::search_contents;
use aura_ui::events::ChangeSource;
use std::sync::mpsc;
use std::time::Duration;

/// Most of a note `read_note` returns.
const READ_LIMIT_BYTES: usize = 256 * 1024;
/// Longest a tool call waits for the service.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// What a sidekick asks of its notes.
pub(crate) enum KeeperCall {
    Read(Option<String>),
    Search(String),
    Edit(EditOp),
}

/// A call and where its answer goes.
pub(crate) struct Call {
    pub(crate) agent: AgentId,
    pub(crate) call: KeeperCall,
    pub(crate) answer: mpsc::Sender<Result<String, String>>,
}

impl NotesHandle {
    fn ask(&self, agent: AgentId, call: KeeperCall) -> Result<String, String> {
        let (answer, rx) = mpsc::channel();
        self.inner
            .inbox
            .send(Input::Keeper(Call {
                agent,
                call,
                answer,
            }))
            .map_err(|_| "Notes isn't running".to_owned())?;
        rx.recv_timeout(CALL_TIMEOUT)
            .map_err(|_| "Notes didn't answer in time".to_owned())?
    }
}

impl NoteKeeper for NotesHandle {
    fn read(&self, agent: AgentId, note: Option<&str>) -> Result<String, String> {
        self.ask(agent, KeeperCall::Read(note.map(str::to_owned)))
    }

    fn search(&self, agent: AgentId, query: &str) -> Result<String, String> {
        self.ask(agent, KeeperCall::Search(query.to_owned()))
    }

    fn edit(&self, agent: AgentId, op: EditOp) -> Result<String, String> {
        self.ask(agent, KeeperCall::Edit(op))
    }
}

/// The note tools of a kernel, through its hub's Notes service: the
/// hub is built after the kernels' tools, so it is looked up per call.
pub(crate) struct HubNotes {
    hub: crate::event_loop::HubLink,
}

impl HubNotes {
    pub(crate) const fn new(hub: crate::event_loop::HubLink) -> Self {
        Self { hub }
    }

    fn notes(&self) -> Result<NotesHandle, String> {
        self.hub
            .hub()
            .and_then(|hub| hub.notes.clone())
            .ok_or_else(|| "Notes isn't running in this session".to_owned())
    }
}

impl NoteKeeper for HubNotes {
    fn read(&self, agent: AgentId, note: Option<&str>) -> Result<String, String> {
        self.notes()?.read(agent, note)
    }

    fn search(&self, agent: AgentId, query: &str) -> Result<String, String> {
        self.notes()?.search(agent, query)
    }

    fn edit(&self, agent: AgentId, op: EditOp) -> Result<String, String> {
        self.notes()?.edit(agent, op)
    }
}

impl Service {
    pub(super) fn keeper(&mut self, call: Call) {
        let result = match call.call {
            KeeperCall::Read(note) => self.read_for(call.agent, note.as_deref()),
            KeeperCall::Search(query) => Ok(self.search_for(&query)),
            KeeperCall::Edit(op) => self.edit_for(call.agent, &op),
        };
        // A gone caller stopped waiting; nothing is left to tell.
        let _ = call.answer.send(result);
    }

    fn chat_note(&self, agent: AgentId) -> Result<NoteRef, String> {
        self.ties
            .note_of(agent)
            .ok_or_else(|| "This chat belongs to no note.".to_owned())
    }

    fn read_for(&self, agent: AgentId, note: Option<&str>) -> Result<String, String> {
        let note = match note {
            Some(text) => NoteRef::parse(text).map_err(|e| format!("{text}: {e}"))?,
            None => self.chat_note(agent)?,
        };
        let text = match self.open.get(&note) {
            Some(live) => live.text.clone(),
            None => match open(&self.roots, &note).map_err(|e| e.to_string())?.body {
                FileBody::Text { text } => text,
                FileBody::Binary { byte_len } => {
                    return Ok(format!("{note} is a binary file of {byte_len} bytes."));
                }
            },
        };
        Ok(cut(&note, &text))
    }

    fn search_for(&mut self, query: &str) -> String {
        self.ensure_indexed();
        let mut lines = Vec::new();
        for entity in self.index.search_labels(query, 10) {
            lines.push(format!(
                "{} {} ({} notes)",
                entity.key.kind.as_str(),
                entity.label,
                entity.notes
            ));
        }
        for hit in search_contents(&self.roots, query, 20) {
            for line in hit.lines {
                lines.push(format!("{}:{}: {}", hit.note, line.line + 1, line.snippet));
            }
        }
        if lines.is_empty() {
            format!("No note holds {query:?}.")
        } else {
            lines.join("\n")
        }
    }

    fn edit_for(&mut self, agent: AgentId, op: &EditOp) -> Result<String, String> {
        let note = self.chat_note(agent)?;
        if !self.may_edit(&note) {
            return Err(
                "The user hasn't let you edit this note: say what you would change.".into(),
            );
        }
        self.load_live(&note)?;
        let live = self.open.get(&note).ok_or("the note can't be edited")?;
        if live.meta.read_only {
            return Err(format!("{note} is read-only."));
        }
        if live.text.len() > EDIT_LIMIT_BYTES {
            return Err(format!(
                "{note} is over {EDIT_LIMIT_BYTES} bytes, too large to edit."
            ));
        }
        let text = live.text.clone();
        let edits = plan(&text, op).map_err(|e| e.to_string())?;
        self.revision(&note, &text, RevisionReason::SidekickEdit);
        let count = edits.len();
        self.change_live(&note, edits, ChangeSource::Sidekick)?;
        tracing::info!(%note, edits = count, "the sidekick edited a note");
        Ok(format!(
            "Edited {note}: {count} change(s). The user sees them now."
        ))
    }

    /// Hold `note`'s live text, reading it if it isn't open.
    fn load_live(&mut self, note: &NoteRef) -> Result<(), String> {
        if self.open.contains_key(note) {
            return Ok(());
        }
        let opened = open(&self.roots, note).map_err(|e| e.to_string())?;
        let FileBody::Text { text } = opened.body else {
            return Err(format!("{note} is a binary file."));
        };
        let live = super::live::LiveNote::new(note.clone(), opened.meta, text);
        self.open.insert(note.clone(), live);
        Ok(())
    }
}

/// `text` of `note` with a line naming it, cut at [`READ_LIMIT_BYTES`].
fn cut(note: &NoteRef, text: &str) -> String {
    let mut end = text.len().min(READ_LIMIT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = format!("{note} ({} bytes):\n{}", text.len(), &text[..end]);
    if end < text.len() {
        out.push_str(&format!("\n(cut at {READ_LIMIT_BYTES} bytes)"));
    }
    out
}
