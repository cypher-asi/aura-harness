//! Images and files attached to the input, and pasting in general.
//!
//! Each attachment puts a chip in the input: `[image N]` or `[file N]`.
//! Deleting the chip drops the attachment, so what is sent is exactly
//! what the input shows. The `+` at the left of the input, Alt+A and
//! `/attach` ask for files to attach (see [`attach`]).

use super::agent_views::input_is_prompt_answer;
use super::image_preview::ImagePreview;
use super::{App, Dialog, ModalKind, NotificationType};
use crate::clipboard::Clipboard;
use crate::events::{Attachment, AttachmentKind};
use aura_core_types::attachments::format_size;
use paths::pasted_image_path;
pub(crate) use sent::{
    caption_of, file_captions, sent_views, with_attachment_views, QueuedAttachments,
};
use std::sync::Arc;

/// Largest image accepted, in bytes: 3.75 MiB is 5 MiB once
/// base64-encoded, the most Anthropic takes per image.
pub const MAX_IMAGE_BYTES: usize = 3 * 1024 * 1024 + 768 * 1024;

/// An image or file waiting in the input under its chip.
#[derive(Debug, Clone)]
pub(crate) struct PendingAttachment {
    label: usize,
    attachment: Attachment,
    /// An image's thumbnail
    preview: Option<Arc<ImagePreview>>,
}

impl PendingAttachment {
    fn chip(&self) -> String {
        self.attachment.chip()
    }

    fn is_image(&self) -> bool {
        self.attachment.kind == AttachmentKind::Image
    }
}

/// How the chat and the ATTACHED strip name `attachment`:
/// `[file 1] report.pdf · 120 KB`.
pub(crate) fn chip_caption(attachment: &Attachment) -> String {
    let size = format_size(attachment.bytes() as u64);
    format!("{} {} \u{b7} {size}", attachment.chip(), attachment.name)
}

impl App {
    /// Images whose chip is still in the input.
    #[must_use]
    pub fn attached_images(&self) -> usize {
        self.input
            .images
            .iter()
            .filter(|p| p.is_image() && self.input.text.contains(&p.chip()))
            .count()
    }

    /// Images and files whose chip is still in the input, those a queued
    /// message being edited carries included.
    #[must_use]
    pub fn attached_count(&self) -> usize {
        let waiting = (self.input.images.iter())
            .filter(|p| self.input.text.contains(&p.chip()))
            .count();
        waiting + self.kept_attachments().len()
    }

    /// Forget images whose chip was deleted from the input, and the
    /// attachments of a queued message being edited likewise.
    fn prune_images(&mut self) {
        let input = &self.input.text;
        self.input.images.retain(|p| input.contains(&p.chip()));
        self.prune_kept();
    }

    /// The attachments to send with `text`, and the images' previews for
    /// the chat, emptying the list either way.
    pub(super) fn take_images(&mut self, text: &str) -> (Vec<Attachment>, Vec<Arc<ImagePreview>>) {
        std::mem::take(&mut self.input.images)
            .into_iter()
            .filter(|p| text.contains(&p.chip()))
            .map(|p| (p.attachment, p.preview))
            .fold((Vec::new(), Vec::new()), |(mut sent, mut shown), (a, p)| {
                sent.push(a);
                shown.extend(p);
                (sent, shown)
            })
    }

    /// Images waiting in the input whose chip is still there, with their
    /// labels, for the thumbnails above it.
    #[must_use]
    pub(crate) fn pending_previews(&self) -> Vec<(usize, Arc<ImagePreview>)> {
        let kept = (self.kept_attachments().iter())
            .filter(|kept| kept.kind == AttachmentKind::Image)
            .filter_map(|kept| Some((kept.label, Arc::clone(kept.preview.as_ref()?))));
        let waiting = (self.input.images.iter())
            .filter(|p| p.is_image() && self.input.text.contains(&p.chip()))
            .filter_map(|p| Some((p.label, Arc::clone(p.preview.as_ref()?))));
        kept.chain(waiting).collect()
    }

    /// The chat thumbnail at a screen cell, using the last frame.
    fn chat_image_at(&self, column: u16, row: u16) -> Option<super::ImageHit> {
        let area = self.areas.chat_text?;
        if !super::contains(Some(area), column, row) {
            return None;
        }
        let line = self.chat.first_line + usize::from(row - area.y);
        let x = column - area.x;
        self.chat
            .image_hits
            .iter()
            .find(|hit| {
                (hit.line..hit.line + hit.rows).contains(&line)
                    && (hit.x..hit.x + hit.width).contains(&x)
            })
            .copied()
    }

    /// Open the image under chip `label` in the input in the image
    /// viewer, at its place in the gallery. Every way to open an image
    /// waiting in the input goes through here: its thumbnail in the
    /// ATTACHED strip and its `[image N]` chip. Whether there was one.
    pub(in crate::app) fn open_pending_image(&mut self, label: usize) -> bool {
        self.open_gallery_at(GalleryOrigin::Pending { label })
    }

    /// Open the image whose thumbnail is at a screen cell, in the chat or
    /// above the input, in the viewer. Returns whether one was opened.
    pub(super) fn open_image_at(&mut self, column: u16, row: u16) -> bool {
        if let Some(&(_, label)) = self
            .chat
            .pending_image_areas
            .iter()
            .find(|(area, _)| super::contains(Some(*area), column, row))
        {
            if self.open_pending_image(label) {
                return true;
            }
        }
        if self.detail.view.is_some() {
            return false;
        }
        let Some(hit) = self.chat_image_at(column, row) else {
            return false;
        };
        self.sent_image_origin(hit.message, hit.index)
            .is_some_and(|origin| self.open_gallery_at(origin))
    }

    /// The thumbnail at a screen cell, for the hover highlight.
    pub(super) fn image_at(&self, column: u16, row: u16) -> Option<super::HoverTarget> {
        if let Some(&(_, kind, label)) = (self.chat.pending_remove_areas.iter())
            .find(|(area, _, _)| super::contains(Some(*area), column, row))
        {
            return Some(super::HoverTarget::RemoveAttachment(kind, label));
        }
        if let Some(&(_, label)) = self
            .chat
            .pending_image_areas
            .iter()
            .find(|(area, _)| super::contains(Some(*area), column, row))
        {
            return Some(super::HoverTarget::PendingImage(label));
        }
        if self.detail.view.is_some() {
            return None;
        }
        self.chat_image_at(column, row)
            .map(|hit| super::HoverTarget::ChatImage(hit.message, hit.index))
    }

    /// Put `chip` at the cursor with a blank on either side.
    fn insert_chip(&mut self, chip: &str) {
        let pos = self.input.cursor_pos.min(self.input.text.len());
        let before = &self.input.text[..pos];
        let after = &self.input.text[pos..];
        let lead = if before.is_empty() || before.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let trail = if after.starts_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let text = format!("{lead}{chip}{trail}");
        self.input.text.insert_str(pos, &text);
        self.input.cursor_pos = pos + text.len();
    }

    /// Ask for the clipboard to be pasted before the next frame (Ctrl+V).
    /// Reading it runs a clipboard tool, which the terminal does outside
    /// key handling.
    pub(super) fn request_paste(&mut self) {
        self.input.paste_requested = true;
    }

    /// Whether Ctrl+V asked for the clipboard, once. The terminal reads it
    /// and hands it to [`Self::paste_clipboard`].
    pub fn take_paste_request(&mut self) -> bool {
        std::mem::take(&mut self.input.paste_requested)
    }

    /// Read the system clipboard and paste it, for frontends other than
    /// the terminal after [`Self::take_paste_request`].
    pub fn paste_from_clipboard(&mut self) {
        self.paste_clipboard(crate::clipboard::read());
    }

    /// Paste what the clipboard held: an image is attached, text is typed.
    /// A prompt's answer only takes text, and so does the terminal's
    /// prompt. For a front end that reads the clipboard itself after
    /// [`Self::take_paste_request`].
    pub fn paste_clipboard(&mut self, clipboard: std::io::Result<Clipboard>) {
        self.ticks.redraw = true;
        match clipboard {
            Ok(Clipboard::Image(_)) if self.modal().is_some() => {}
            Ok(Clipboard::Image(_)) if self.terminal_pane() => {
                self.notifications.show(Some((
                    "The clipboard holds an image; only text can be pasted at the terminal prompt"
                        .to_string(),
                    NotificationType::Warning,
                )));
            }
            Ok(Clipboard::Image(_)) if input_is_prompt_answer(self.chat_state) => {
                self.notifications.show(Some((
                    "The clipboard holds an image; only text can be pasted here".to_string(),
                    NotificationType::Warning,
                )));
            }
            Ok(Clipboard::Image(bytes)) => {
                if let Err(problem) = self.attach_image(&bytes) {
                    self.notifications
                        .show(Some((problem, NotificationType::Warning)));
                }
            }
            Ok(Clipboard::Text(text)) => self.handle_paste(&text),
            Ok(Clipboard::Empty) => {
                self.notifications.show(Some((
                    "The clipboard is empty".to_string(),
                    NotificationType::Warning,
                )));
            }
            Err(e) => {
                self.notifications.show(Some((
                    format!("Cannot read the clipboard: {e}"),
                    NotificationType::Error,
                )));
            }
        }
        self.sync_mentions();
    }

    /// Handle text pasted into the terminal. A path to an image file
    /// attaches the image, except at the TERMINAL tab's prompt, where it
    /// is typed; other text is inserted at the cursor, newlines included,
    /// instead of sending the message at the first one.
    pub fn handle_paste(&mut self, text: &str) {
        if let Some(modal) = self.modal() {
            // Of the modals, only the forms have fields to paste into.
            if modal == ModalKind::Dialog(Dialog::Form) {
                self.notifications.show(None);
                self.paste_into_form(text);
            }
            return;
        }
        if self.paste_into_pty(text) {
            return;
        }
        if self.detail.view.is_some()
            || self.paste_into_note(text)
            || self.paste_into_group_rename(text)
            || self.paste_into_list_search(text)
            || self.paste_into_integration_page(text)
        {
            return;
        }
        self.notifications.show(None);
        self.clear_selection();
        if input_is_prompt_answer(self.chat_state) {
            self.insert_text(text.trim().replace(['\r', '\n'], "").as_str());
        } else if let Some(path) = (!self.terminal_pane())
            .then(|| pasted_image_path(text))
            .flatten()
        {
            self.attach_image_file(&path);
        } else {
            let text = if text.contains('\r') {
                std::borrow::Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
            } else {
                std::borrow::Cow::Borrowed(text)
            };
            // The notice it leaves says how much went in, or why none did.
            self.insert_pasted(&text);
        }
        self.sync_mentions();
    }

    fn attach_image_file(&mut self, path: &std::path::Path) {
        if let Err(problem) = self.attach_path(path) {
            self.notifications
                .show(Some((problem, NotificationType::Warning)));
        }
    }

    fn insert_text(&mut self, text: &str) {
        self.delete_input_selection();
        let pos = self.input.cursor_pos.min(self.input.text.len());
        self.input.text.insert_str(pos, text);
        self.input.cursor_pos = pos + text.len();
        self.input.reset_slash_menu();
    }
}

pub(crate) mod attach;
mod paths;
mod placements;
mod viewer;
pub(crate) use viewer::{Gallery, GalleryOrigin, ViewerButton, ViewerButtons};
mod sent;
#[cfg(test)]
mod tests;
pub(crate) mod tokens;
#[cfg(test)]
pub(crate) mod viewer_tests;
