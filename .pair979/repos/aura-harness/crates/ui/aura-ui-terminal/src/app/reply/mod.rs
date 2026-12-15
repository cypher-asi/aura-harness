//! Replying to a message of the chat. Reply, in the chat's right-click
//! menu on a message (`context_menu/text.rs`), starts a reply; a card
//! over the input says to what (`renderer/reply_card`), and the next
//! message the user sends to that chat carries the quote
//! (`aura_ui::reply`, which documents the text the agent reads).
//!
//! - The quote is taken when the menu opens ([`App::reply_to_block`]),
//!   so what the chat does while the menu is open cannot change it.
//! - A reply belongs to the chat it was picked in: the card shows only
//!   while that agent's chat is on screen with its input box, outside the
//!   TERMINAL tab ([`App::shown_reply`]); switching chats hides it and
//!   switching back shows it again. Reply in another chat replaces it.
//! - Sending a message to that chat takes it ([`App::take_reply_for`]),
//!   `/plan` included. Other slash commands, builds, review answers and
//!   terminal commands leave it for the next message.
//! - Only the card's close button cancels it; Esc keeps its meanings.

use super::{contains, App};
use aura_ui::reply::ReplyTo;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

/// The reply being written, and where its card was drawn.
#[derive(Debug, Default)]
pub(crate) struct ReplyState {
    /// The chat it is in (hex id of its agent) and what it quotes
    pending: Option<(String, ReplyTo)>,
    /// The card's close button in the last frame
    pub(in crate::app) close: Option<Rect>,
    /// Whether the pointer is on the close button
    close_lit: bool,
}

impl App {
    /// The block of the chat drawn in the grid at a screen cell, by the
    /// last frame's layout.
    pub(in crate::app) fn chat_block_at(&self, column: u16, row: u16) -> Option<u64> {
        let area = self.areas.chat_text?;
        if !contains(Some(area), column, row) {
            return None;
        }
        let line = self.chat.first_line + usize::from(row - area.y);
        let (block, _, _) = self.chat.chat_lines.block_at_row(line)?;
        Some(block)
    }

    /// What a reply to block `block` of the chat on screen quotes; `None`
    /// when it is no message, and on the TERMINAL tab.
    pub(in crate::app) fn reply_to_block(&self, block: u64) -> Option<Box<ReplyTo>> {
        if self.terminal_pane() {
            return None;
        }
        let posts = self.channels.coordinator_posts(&self.active_agent_id);
        let reply = (self.chat.chat_lines).reply_of(block, (&self.messages, posts))?;
        Some(Box::new(reply))
    }

    /// Start a reply quoting `reply` in the chat on screen, and give the
    /// keys back to the input.
    pub(crate) fn start_reply(&mut self, reply: ReplyTo) {
        self.reply.pending = Some((self.active_agent_id.clone(), reply));
        self.leave_list_search();
        self.finish_group_rename(true);
        self.ticks.redraw = true;
    }

    /// Drop the reply being written. Returns whether there was one.
    pub fn cancel_reply(&mut self) -> bool {
        self.reply.close_lit = false;
        self.ticks.redraw = true;
        self.reply.pending.take().is_some()
    }

    /// The reply the card shows: the one being written, while its chat is
    /// on screen with its input box.
    pub(crate) fn shown_reply(&self) -> Option<&ReplyTo> {
        let (agent_id, reply) = self.reply.pending.as_ref()?;
        let shown = *agent_id == self.active_agent_id
            && !self.terminal_pane()
            && !self.input_minimized()
            && !self.page_in_chat_column()
            && !self.no_agent_on_screen();
        shown.then_some(reply)
    }

    /// Take the reply being written in `agent_id`'s chat, to send.
    pub(crate) fn take_reply_for(&mut self, agent_id: &str) -> Option<ReplyTo> {
        if self.reply.pending.as_ref()?.0 != agent_id {
            return None;
        }
        self.reply.close_lit = false;
        self.reply.pending.take().map(|(_, reply)| reply)
    }

    /// `text` as sent to `agent_id`: with the quote of the reply being
    /// written in its chat, which it takes, before it.
    pub(crate) fn with_reply(&mut self, agent_id: &str, text: String) -> String {
        match self.take_reply_for(agent_id) {
            Some(reply) => reply.wrap(&text),
            None => text,
        }
    }

    /// Note where the card's close button was drawn this frame, and
    /// whether the pointer is on it.
    pub(crate) fn set_reply_close(&mut self, area: Option<Rect>) {
        self.reply.close = area;
        if area.is_none() {
            self.reply.close_lit = false;
        }
    }

    /// Whether the pointer is on the card's close button.
    pub(crate) const fn reply_close_lit(&self) -> bool {
        self.reply.close_lit
    }

    /// The pointer on the card's close button: a move lights it, a left
    /// press cancels the reply. Returns whether the event was the card's.
    pub(in crate::app) fn reply_card_mouse(&mut self, mouse: MouseEvent) -> bool {
        let on = contains(self.reply.close, mouse.column, mouse.row);
        if on != self.reply.close_lit && mouse.kind == MouseEventKind::Moved {
            self.reply.close_lit = on;
            self.ticks.redraw = true;
        }
        if !on {
            return false;
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.cancel_reply();
                self.clear_selection();
                true
            }
            MouseEventKind::Moved | MouseEventKind::Up(MouseButton::Left) => true,
            _ => false,
        }
    }
}
