//! The input's attachment tokens: each `[image N]` or `[file N]` in the
//! draft whose attachment is waiting under it. A token edits as one
//! character ([`crate::app::line_edit::atoms`]), is drawn in the accent
//! ([`crate::design::attachment_token`]), and a click on an image's opens
//! the image as a click on its thumbnail does. Deleting a token drops its
//! attachment at once, so the token and the ATTACHED strip never
//! disagree, and typing the chip again brings nothing back.
//!
//! Tokens are live only while the input holds the chat draft or a queued
//! message being edited, whose chips name the attachments it already
//! carries (`queue_panel::kept`): not while it asks for a path to
//! attach, a sign-in or another prompt's answer. Those texts must
//! neither edit the draft's attachments nor drop them.

use super::super::agent_views::input_is_prompt_answer;
use super::super::App;
use crate::events::AttachmentKind;
use ratatui::layout::Rect;
use std::ops::Range;

/// One live token: its bytes in the input's text, its kind and number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InputToken {
    pub(crate) bytes: Range<usize>,
    pub(crate) kind: AttachmentKind,
    pub(crate) label: usize,
}

impl App {
    /// Whether the input's text is the chat draft, whose attachment
    /// tokens are live.
    fn tokens_live(&self) -> bool {
        !input_is_prompt_answer(self.chat_state) && self.input.attach_draft.is_none()
    }

    /// Every live token in the input's text, in order.
    #[must_use]
    pub(crate) fn input_tokens(&self) -> Vec<InputToken> {
        if !self.tokens_live() {
            return Vec::new();
        }
        let text = &self.input.text;
        let waiting = (self.input.images.iter()).map(|p| (p.attachment.kind, p.label));
        let kept = (self.kept_attachments().iter()).map(|kept| (kept.kind, kept.label));
        let mut tokens: Vec<InputToken> = waiting
            .chain(kept)
            .flat_map(|(kind, label)| {
                let chip = kind.chip(label);
                let len = chip.len();
                (text.match_indices(&chip).map(move |(at, _)| InputToken {
                    bytes: at..at + len,
                    kind,
                    label,
                }))
                .collect::<Vec<_>>()
            })
            .collect();
        tokens.sort_by_key(|token| token.bytes.start);
        tokens
    }

    /// The bytes of each live token, the atoms the input edits around.
    pub(crate) fn input_token_atoms(&self) -> Vec<Range<usize>> {
        (self.input_tokens().into_iter())
            .map(|token| token.bytes)
            .collect()
    }

    /// The chips of the attachments whose token is live, for drawing them
    /// in the accent; a chip typed with nothing under it stays text.
    #[must_use]
    pub(crate) fn live_chips(&self) -> Vec<String> {
        if !self.tokens_live() {
            return Vec::new();
        }
        let kept = self
            .kept_attachments()
            .iter()
            .map(super::super::queue_panel::KeptAttachment::chip);
        self.input
            .images
            .iter()
            .map(|p| p.chip())
            .chain(kept)
            .collect()
    }

    /// Drop the attachments whose token left the draft, after an edit:
    /// a token and its preview go together.
    pub(crate) fn prune_deleted_tokens(&mut self) {
        if self.tokens_live() {
            self.prune_images();
        }
    }

    /// The number of the image whose token covers character `chars` of
    /// the input's text, if one does.
    #[must_use]
    pub fn input_token_at(&self, chars: usize) -> Option<usize> {
        let text = &self.input.text;
        let byte = text.char_indices().nth(chars).map(|(at, _)| at)?;
        (self.input_tokens().into_iter())
            .find(|token| token.kind == AttachmentKind::Image && token.bytes.contains(&byte))
            .map(|token| token.label)
    }

    /// Open the image whose token covers character `chars` of the input,
    /// as a click on its thumbnail does. Nothing opens under a modal.
    /// Returns whether it opened.
    pub fn open_input_token(&mut self, chars: usize) -> bool {
        if self.modal().is_some() {
            return false;
        }
        let Some(label) = self.input_token_at(chars) else {
            return false;
        };
        self.open_pending_image(label)
    }

    /// Record where the input's image tokens were drawn this frame.
    pub(crate) fn set_input_token_areas(&mut self, areas: Vec<(Rect, usize)>) {
        self.chat.input_token_areas = areas;
    }

    /// Open the image whose token the terminal drew at a screen cell.
    /// Returns whether one opened.
    pub(in crate::app) fn click_input_token(&mut self, column: u16, row: u16) -> bool {
        let label = (self.chat.input_token_areas.iter())
            .find(|(area, _)| crate::app::contains(Some(*area), column, row))
            .map(|&(_, label)| label);
        label.is_some_and(|label| self.modal().is_none() && self.open_pending_image(label))
    }
}
