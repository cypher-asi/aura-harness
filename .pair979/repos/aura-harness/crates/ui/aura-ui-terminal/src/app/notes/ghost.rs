//! The sidekick's edit shown while it streams: once its `edit_note`
//! call says enough (`aura_core_notes::edit_preview`), the editor shows
//! the text it takes out struck through and faint, and what it puts in
//! after it in green, as a ghost layer over the note. The note, its
//! undo and its autosave never hold the ghost; it goes when the call
//! finishes, and the edit itself then lands as one undo step
//! (`NotesUpdate::Changed`).
//!
//! Shown only for the note's own chat on screen, while the note may be
//! edited and its switch lets the sidekick edit it.

use super::shown::{mark, Marking, Shown};
use super::{App, OpenNote};
use crate::app::shell::ShellApp;
use crate::components::{Activity, ToolStatus};
use aura_core_notes::edit_preview::{ghost, GhostEdit};
use aura_core_notes::settings::MarkdownMode;
use zui::kit::{Edit, Origin, TextAreaProps, Transaction};

/// The class of text the sidekick's edit takes out.
pub(crate) const GHOST_OLD: &str = "notes-ghost-old";
/// The class of text the sidekick's edit puts in.
pub(crate) const GHOST_NEW: &str = "notes-ghost-new";
/// The tool whose call is previewed.
const EDIT_TOOL: &str = "edit_note";

impl App {
    /// What the note's sidekick's running `edit_note` call will do to the
    /// note on screen, as far as its arguments tell yet.
    pub(crate) fn sidekick_ghost(&self) -> Option<Vec<GhostEdit>> {
        let notes = &self.shell.notes;
        if self.shell_app() != ShellApp::Notes
            || notes.side.chat.as_deref() != Some(self.active_agent_id.as_str())
        {
            return None;
        }
        let open = notes
            .note
            .as_ref()
            .filter(|open| open.editable() && open.view.edit_switch)?;
        let args =
            self.messages
                .iter()
                .rev()
                .find_map(|message| match message.activity_step() {
                    Some(Activity::Tool(step))
                        if step.name == EDIT_TOOL && step.status == ToolStatus::Running =>
                    {
                        Some(step.args.as_str())
                    }
                    _ => None,
                })?;
        ghost(open.editor.text(), args)
    }
}

impl OpenNote {
    /// The editor as drawn with `edits` ghosted over the note: each new
    /// text put in after the text it replaces, both marked, the caret
    /// kept where it is in the note.
    pub(crate) fn ghosted(
        &self,
        edits: &[GhostEdit],
        mode: MarkdownMode,
        props: &TextAreaProps,
    ) -> Shown {
        let mut editor = self.editor.clone();
        let tx = Transaction {
            edits: edits
                .iter()
                .filter(|edit| !edit.new.is_empty())
                .map(|edit| Edit {
                    range: edit.old.end..edit.old.end,
                    insert: edit.new.clone(),
                })
                .collect(),
            anchor: 0,
            head: 0,
        };
        editor.apply(&tx, Origin::Remote);
        let mut classes = Vec::with_capacity(edits.len() * 2);
        let mut shift = 0;
        for edit in edits {
            let old = edit.old.start + shift..edit.old.end + shift;
            let new = old.end..old.end + edit.new.len();
            shift += edit.new.len();
            if !old.is_empty() {
                classes.push((old, GHOST_OLD));
            }
            if !new.is_empty() {
                classes.push((new, GHOST_NEW));
            }
        }
        let mut decorations =
            super::preview::decorations(editor.text(), mode == MarkdownMode::LivePreview);
        mark(&mut decorations, &classes);
        let marked = classes
            .iter()
            .filter(|(_, class)| *class == GHOST_OLD)
            .map(|(range, _)| (range.clone(), Marking::Strike))
            .collect();
        let mut props = props.clone();
        props.decorations = decorations;
        Shown {
            editor,
            props,
            marked,
        }
    }
}
