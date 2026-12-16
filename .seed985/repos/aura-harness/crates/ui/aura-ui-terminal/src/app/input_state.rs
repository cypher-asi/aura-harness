//! What the input box holds: the text and its cursor, the histories it
//! recalls from, its menus, pasted images and scroll.

use super::{
    images::{attach::AttachDraft, PendingAttachment},
    mentions::MentionMenu,
    InputView,
};
use crate::clipboard::Peek;
use crate::input::InputHistory;

/// The input box's text, cursor, history, menus, images and scroll.
#[derive(Debug, Default)]
pub(crate) struct InputState {
    /// Current input text: the draft of the kind the chat tab on screen
    /// types (`chat_drafts`)
    pub(crate) text: String,
    /// The drafts of the agent on screen not on the line: the command
    /// while a message is typed, the message while a command is
    pub(crate) aside: super::chat_drafts::AgentDrafts,
    /// Input history for navigation
    pub(crate) history: InputHistory,
    /// Cursor position in input
    pub(crate) cursor_pos: usize,
    /// What of the text is selected (Ctrl+A, Shift with a move, the
    /// pointer or the right-click menu)
    pub(crate) selection: Option<super::line_select::LineSelection>,
    /// A press on the text the pointer is dragging, while the button is
    /// down
    pub(crate) drag: Option<super::line_select::drag::LineDrag>,
    /// Presses on the text in a row, for double and triple clicks in the
    /// terminal
    pub(crate) clicks: super::line_select::clicks::ClickCounter,
    /// The rows of the text the terminal drew last frame, for the
    /// pointer
    pub(crate) cells: Option<super::input_pointer::cells::InputCells>,
    /// Commands run at the terminal prompt, recalled there instead of chat
    /// history
    pub(crate) command_history: InputHistory,
    /// Highlighted row in the slash menu
    pub(crate) slash_cursor: usize,
    /// Whether Esc closed the slash menu (until the input is edited)
    pub(crate) slash_dismissed: bool,
    /// `@` file picker shown while an `@path` word is typed
    pub(crate) mentions: MentionMenu,
    /// Images and files attached to the input, each under its chip
    pub(crate) images: Vec<PendingAttachment>,
    /// Whether files to attach were asked for before the next frame
    pub(crate) attach_requested: bool,
    /// The draft set aside while the input asks for a path to attach
    pub(crate) attach_draft: Option<AttachDraft>,
    /// Whether Ctrl+V asked for the clipboard before the next frame
    pub(crate) paste_requested: bool,
    /// Whether a middle click asked for the primary selection before the
    /// next frame
    pub(crate) primary_paste_requested: bool,
    /// Where the wheel scrolled the input box's text, if it did
    pub(crate) input_view: Option<InputView>,
    /// How the text menu asks whether the clipboard holds anything
    pub(crate) peek: PeekClipboard,
}

/// How to ask whether the clipboard holds anything to paste: the system's
/// clipboard, except in this crate's tests, which never ask the machine
/// and get [`Peek::Unknown`] unless a test sets an answer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PeekClipboard(pub(crate) fn() -> Peek);

impl Default for PeekClipboard {
    fn default() -> Self {
        if cfg!(test) {
            Self(|| Peek::Unknown)
        } else {
            Self(crate::clipboard::peek)
        }
    }
}

impl InputState {
    /// Reopen the menu at its first row after the input was edited.
    pub(crate) fn reset_slash_menu(&mut self) {
        self.slash_cursor = 0;
        self.slash_dismissed = false;
    }
}
