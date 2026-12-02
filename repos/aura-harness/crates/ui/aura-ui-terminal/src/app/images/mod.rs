//! Images and files attached to the input, and pasting in general.
//!
//! Each attachment puts a chip in the input: `[image N]` or `[file N]`.
//! Deleting the chip drops the attachment, so what is sent is exactly
//! what the input shows. The `+` at the left of the input, Alt+A and
//! `/attach` ask for files to attach (see [`attach`]).

use super::agent_views::input_is_prompt_answer;
use super::image_preview::{ImagePreview, ImageView};
use super::{App, Dialog, ModalKind, NotificationType};
use crate::clipboard::Clipboard;
use crate::components::Message;
use crate::events::{Attachment, AttachmentKind, AttachmentView};
use aura_core_types::attachments::format_size;
use paths::pasted_image_path;
use std::sync::Arc;

/// Largest image accepted, in bytes: 3.75 MiB is 5 MiB once
/// base64-encoded, the most Anthropic takes per image.
pub const MAX_IMAGE_BYTES: usize = 3 * 1024 * 1024 + 768 * 1024;

/// Messages with images waiting for a busy agent whose previews are kept.
const MAX_QUEUED_MESSAGES: usize = 16;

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

/// `message` showing `views`, the attachments a sent message came with:
/// thumbnails of the images whose bytes were read, chips for the rest.
pub(crate) fn with_attachment_views(message: Message, views: &[AttachmentView]) -> Message {
    if views.is_empty() {
        return message;
    }
    let mut previews = Vec::new();
    let mut chips = Vec::new();
    for view in views {
        match &view.preview {
            Some(bytes) if view.kind == AttachmentKind::Image => {
                previews.push(ImagePreview::new(bytes.to_vec(), &view.media_type));
            }
            _ => {
                let size = format_size(view.bytes);
                let chip = (view.label > 0).then(|| view.kind.chip(view.label));
                chips.push(match chip {
                    Some(chip) => format!("{chip} {} \u{b7} {size}", view.name),
                    None => format!("{} \u{b7} {size}", view.name),
                });
            }
        }
    }
    message
        .with_images(previews)
        .with_files(chips)
        .with_attachments(views.to_vec())
}

/// `attachments` as the message they are sent with shows them, before
/// they are stored: no upload id or workspace path yet, and an image's
/// bytes kept for its thumbnail.
pub(crate) fn sent_views(attachments: &[Attachment]) -> Vec<AttachmentView> {
    attachments
        .iter()
        .map(|attachment| AttachmentView {
            upload_id: None,
            kind: attachment.kind,
            name: attachment.name.clone(),
            media_type: attachment.media_type.clone(),
            bytes: attachment.bytes() as u64,
            label: attachment.label,
            workspace_path: String::new(),
            local_path: None,
            preview: (attachment.kind == AttachmentKind::Image)
                .then(|| Arc::clone(&attachment.data)),
        })
        .collect()
}

/// The chips the sent message shows for the files of `attachments`; the
/// images show as thumbnails.
pub(crate) fn file_chips(attachments: &[Attachment]) -> Vec<String> {
    attachments
        .iter()
        .filter(|a| a.kind == AttachmentKind::File)
        .map(chip_caption)
        .collect()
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

    /// Images and files whose chip is still in the input.
    #[must_use]
    pub fn attached_count(&self) -> usize {
        self.input
            .images
            .iter()
            .filter(|p| self.input.text.contains(&p.chip()))
            .count()
    }

    /// Forget images whose chip was deleted from the input.
    fn prune_images(&mut self) {
        let input = &self.input.text;
        self.input.images.retain(|p| input.contains(&p.chip()));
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
        self.input
            .images
            .iter()
            .filter(|p| p.is_image() && self.input.text.contains(&p.chip()))
            .filter_map(|p| Some((p.label, Arc::clone(p.preview.as_ref()?))))
            .collect()
    }

    /// Keep the previews of a message sent to a busy agent until the chat
    /// shows it.
    pub(super) fn queue_image_previews(&mut self, text: &str, previews: Vec<Arc<ImagePreview>>) {
        if previews.is_empty() {
            return;
        }
        self.chat
            .queued_images
            .push_back((text.to_string(), previews));
        while self.chat.queued_images.len() > MAX_QUEUED_MESSAGES {
            self.chat.queued_images.pop_front();
        }
    }

    /// The previews queued for a message reading `text`, once.
    pub(super) fn take_queued_previews(&mut self, text: &str) -> Vec<Arc<ImagePreview>> {
        self.chat
            .queued_images
            .iter()
            .position(|(queued, _)| queued == text)
            .and_then(|at| self.chat.queued_images.remove(at))
            .map(|(_, previews)| previews)
            .unwrap_or_default()
    }

    /// Open `preview` over the chat panel.
    pub(in crate::app) fn open_image(&mut self, preview: Arc<ImagePreview>, label: usize) {
        let view = ImageView::new(preview, format!("IMAGE {label}"));
        self.open_detail(super::DetailView::Image(Box::new(view)));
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

    /// Open the image whose thumbnail is at a screen cell, in the chat or
    /// above the input. Returns whether one was opened.
    pub(super) fn open_image_at(&mut self, column: u16, row: u16) -> bool {
        if let Some(&(_, label)) = self
            .chat
            .pending_image_areas
            .iter()
            .find(|(area, _)| super::contains(Some(*area), column, row))
        {
            let preview = self
                .input
                .images
                .iter()
                .find(|p| p.is_image() && p.label == label)
                .and_then(|p| p.preview.clone());
            if let Some(preview) = preview {
                self.open_image(preview, label);
                return true;
            }
        }
        if self.detail.view.is_some() {
            return false;
        }
        let Some(hit) = self.chat_image_at(column, row) else {
            return false;
        };
        let preview = self
            .messages
            .iter()
            .find(|m| m.version().0 == hit.message)
            .and_then(|m| m.images().get(hit.index))
            .map(Arc::clone);
        match preview {
            Some(preview) => {
                self.open_image(preview, hit.index + 1);
                true
            }
            None => false,
        }
    }

    /// The thumbnail at a screen cell, for the hover highlight.
    pub(super) fn image_at(&self, column: u16, row: u16) -> Option<super::HoverTarget> {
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

    /// Open the image on screen in the system's image viewer.
    pub(super) fn open_image_externally(&mut self) {
        let Some(super::DetailView::Image(view)) = &self.detail.view else {
            return;
        };
        self.notifications.show(Some(match view.open_externally() {
            Ok(path) => (
                format!("Opened {}", path.display()),
                NotificationType::Success,
            ),
            Err(e) => (
                format!("Cannot open the image: {e}"),
                NotificationType::Error,
            ),
        }));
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
    /// A prompt's answer only takes text.
    pub(crate) fn paste_clipboard(&mut self, clipboard: std::io::Result<Clipboard>) {
        self.ticks.redraw = true;
        match clipboard {
            Ok(Clipboard::Image(_)) if self.modal().is_some() => {}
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
    /// attaches the image; other text is inserted at the cursor, newlines
    /// included, instead of sending the message at the first one.
    pub fn handle_paste(&mut self, text: &str) {
        if let Some(modal) = self.modal() {
            // Of the modals, only the channel form has a field to paste into.
            if modal == ModalKind::Dialog(Dialog::ChannelForm) {
                self.notifications.show(None);
                self.paste_into_channel_form(text);
            }
            return;
        }
        if self.detail.view.is_some() {
            return;
        }
        self.notifications.show(None);
        self.clear_selection();
        if input_is_prompt_answer(self.chat_state) {
            self.insert_text(text.trim().replace(['\r', '\n'], "").as_str());
        } else if let Some(path) = pasted_image_path(text) {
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
        let pos = self.input.cursor_pos.min(self.input.text.len());
        self.input.text.insert_str(pos, text);
        self.input.cursor_pos = pos + text.len();
        self.input.reset_slash_menu();
    }
}

pub(crate) mod attach;
mod paths;
mod placements;
#[cfg(test)]
mod tests;
