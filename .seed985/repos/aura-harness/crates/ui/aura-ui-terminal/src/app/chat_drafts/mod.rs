//! Each agent's two drafts: the message typed for its chat and the
//! command typed at its terminal prompt.
//!
//! The chat panel's tabs share one input line, but what it types differs:
//! TERMINAL runs the line as a shell command, every other tab sends it as
//! a message. So the line holds the draft of the kind the tab on screen
//! types, and the other kind waits in [`InputState::aside`] until a tab of
//! its kind comes back. Switching tabs never carries text from one prompt
//! to the other, and never loses it. Switching agents moves both drafts
//! with their agent (`agent_views`).
//!
//! While a prompt holds the line (a login, a key, a path to attach: see
//! [`input_is_prompt_answer`]), the drafts stay where they are; a draft
//! that waits then is not overwritten by the empty line the prompt leaves.
//!
//! [`InputState::aside`]: super::input_state::InputState::aside

use super::agent_views::input_is_prompt_answer;
use super::queue_panel::Draft;
use super::{App, ChatTab};

#[cfg(test)]
mod tests;

/// What a chat tab's input line types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DraftKind {
    /// A message to the agent: CHAT, GRAPH, TIME, LOG and SWARM
    Message,
    /// A shell command: TERMINAL
    Command,
}

impl DraftKind {
    /// The kind of draft `tab`'s input line types.
    pub(crate) const fn of(tab: ChatTab) -> Self {
        match tab {
            ChatTab::Terminal => Self::Command,
            ChatTab::Chat | ChatTab::Graph | ChatTab::Time | ChatTab::Log | ChatTab::Swarm => {
                Self::Message
            }
        }
    }
}

/// An agent's drafts that are not on the input line.
#[derive(Debug, Default)]
pub(crate) struct AgentDrafts {
    message: Draft,
    command: Draft,
}

impl AgentDrafts {
    fn slot(&mut self, kind: DraftKind) -> &mut Draft {
        match kind {
            DraftKind::Message => &mut self.message,
            DraftKind::Command => &mut self.command,
        }
    }

    /// Take the draft of `kind` out, leaving none.
    pub(crate) fn take(&mut self, kind: DraftKind) -> Draft {
        std::mem::take(self.slot(kind))
    }

    /// Keep `draft` as the one of `kind`. An empty one keeps the draft
    /// already waiting there, put aside while a prompt held the line;
    /// otherwise the slot was emptied when its draft went on the line, so
    /// a draft cleared there stays cleared.
    pub(crate) fn put(&mut self, kind: DraftKind, draft: Draft) {
        if !draft.is_empty() {
            *self.slot(kind) = draft;
        }
    }

    /// Whether neither draft holds anything typed or pasted.
    pub(crate) fn is_empty(&self) -> bool {
        self.message.is_empty() && self.command.is_empty()
    }
}

impl App {
    /// The kind of draft the input line holds. It follows `terminal_mode`,
    /// which only [`Self::switch_draft_kind`]'s caller changes.
    pub(crate) const fn draft_kind(&self) -> DraftKind {
        if self.terminal_mode {
            DraftKind::Command
        } else {
            DraftKind::Message
        }
    }

    /// Before the chat panel turns to `tab`: when `tab` types the other
    /// kind of draft, put the line's draft aside and bring back the one
    /// `tab` was left with. An edit of a queued message or of a plan is
    /// given up first, as when another agent comes on screen, so the draft
    /// it set aside is the one kept. Nothing moves while a prompt holds
    /// the line.
    pub(super) fn switch_draft_kind(&mut self, tab: ChatTab) {
        let from = self.draft_kind();
        let to = DraftKind::of(tab);
        if from == to || input_is_prompt_answer(self.chat_state) {
            return;
        }
        self.cancel_queue_edit();
        self.drop_parked_edit();
        self.stop_review_edit();
        let outgoing = self.take_draft(String::new());
        let incoming = self.input.aside.take(to);
        self.input.aside.put(from, outgoing);
        self.restore_draft(incoming);
        self.forget_draft_followers();
    }

    /// Drop what followed the text the line held before its draft was
    /// swapped: its selection, the wheel's place, the menus and where
    /// history browsing was.
    pub(super) fn forget_draft_followers(&mut self) {
        self.input.selection = None;
        self.input.drag = None;
        self.input.input_view = None;
        self.input.reset_slash_menu();
        self.close_mentions();
        self.input.history.reset();
        self.input.command_history.reset();
    }
}
