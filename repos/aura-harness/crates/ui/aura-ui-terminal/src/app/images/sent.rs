//! Attachments of sent messages: how the chat shows them, and their
//! upload state.
//!
//! A message goes out with its attachments pending. The app stages them
//! in its upload store and says how it went for the agent's oldest
//! message still sending ([`UiCommand::AttachmentsStored`] or
//! [`UiCommand::AttachmentsFailed`]); the event loop stages each agent's
//! messages in order, so that is the one. A message sent to a busy agent
//! waits in [`QueuedAttachments`] until its turn shows it, and is
//! settled there when the word comes first.
//!
//! [`UiCommand::AttachmentsStored`]: crate::events::UiCommand::AttachmentsStored
//! [`UiCommand::AttachmentsFailed`]: crate::events::UiCommand::AttachmentsFailed

use super::super::image_preview::ImagePreview;
use crate::app::App;
use crate::components::Message;
use crate::events::{Attachment, AttachmentKind, AttachmentView, UploadState};
use aura_core_types::attachments::format_size;
use std::sync::Arc;

/// Messages with attachments waiting for a busy agent that are kept.
const MAX_QUEUED_MESSAGES: usize = 16;

/// What a message sent to a busy agent shows once its turn comes.
#[derive(Debug, Clone)]
pub(crate) struct QueuedAttachments {
    /// The message's text, which finds it again
    pub(crate) text: String,
    /// Its images' thumbnails
    pub(crate) previews: Vec<Arc<ImagePreview>>,
    /// Its attachments as sent
    pub(crate) views: Vec<AttachmentView>,
}

#[cfg(test)]
impl QueuedAttachments {
    /// A queued message reading `text` with nothing to show.
    pub(crate) fn named(text: &str) -> Self {
        Self {
            text: text.to_string(),
            previews: Vec::new(),
            views: Vec::new(),
        }
    }
}

/// `message` showing `views`, the attachments a sent message came with:
/// thumbnails of the images whose bytes were read, chips for the rest.
pub(crate) fn with_attachment_views(message: Message, views: &[AttachmentView]) -> Message {
    if views.is_empty() {
        return message;
    }
    let previews = views
        .iter()
        .filter(|view| has_thumbnail(view))
        .filter_map(|view| {
            let bytes = view.preview.as_ref()?;
            Some(ImagePreview::new(bytes.to_vec(), &view.media_type))
        })
        .collect();
    message
        .with_images(previews)
        .with_files(file_captions(views))
        .with_attachments(views.to_vec())
}

/// `attachments` as the message they are sent with shows them: pending.
pub(crate) fn sent_views(attachments: &[Attachment]) -> Vec<AttachmentView> {
    attachments.iter().map(AttachmentView::unsent).collect()
}

/// Whether `view` shows as a thumbnail in the terminal.
fn has_thumbnail(view: &AttachmentView) -> bool {
    view.kind == AttachmentKind::Image && view.preview.is_some()
}

/// The chips a sent message shows under its text for `views`: every
/// file, and the images with no thumbnail or that failed, with where
/// their upload stands, `[file 1] report.pdf · 120 KB · sending…`.
pub(crate) fn file_captions(views: &[AttachmentView]) -> Vec<String> {
    views
        .iter()
        .filter(|view| !has_thumbnail(view) || matches!(view.state, UploadState::Failed(_)))
        .map(caption_of)
        .collect()
}

/// `view`'s chip caption.
fn caption_of(view: &AttachmentView) -> String {
    let size = format_size(view.bytes);
    let mut caption = match (view.label > 0).then(|| view.kind.chip(view.label)) {
        Some(chip) => format!("{chip} {} \u{b7} {size}", view.name),
        None => format!("{} \u{b7} {size}", view.name),
    };
    match view.state {
        UploadState::Pending => caption.push_str(" \u{b7} sending\u{2026}"),
        UploadState::Failed(_) => caption.push_str(" \u{b7} failed"),
        UploadState::Stored => {}
    }
    caption
}

/// Whether `views` still sending are the ones `sent` names, in order.
fn awaits(views: &[AttachmentView], sent: &[AttachmentView]) -> bool {
    let pending = views.iter().filter(|view| view.is_pending());
    !sent.is_empty()
        && pending.clone().count() == sent.len()
        && pending
            .zip(sent)
            .all(|(view, sent)| (view.kind, view.label) == (sent.kind, sent.label))
}

/// `views` with each one still sending settled by the one of `sent` in
/// its place.
fn settled(
    views: &[AttachmentView],
    sent: &[AttachmentView],
    settle: impl Fn(&AttachmentView, &AttachmentView) -> AttachmentView,
) -> Vec<AttachmentView> {
    let mut sent = sent.iter();
    views
        .iter()
        .map(
            |view| match view.is_pending().then(|| sent.next()).flatten() {
                Some(word) => settle(view, word),
                None => view.clone(),
            },
        )
        .collect()
}

impl App {
    /// Keep what a message sent to a busy agent shows until its turn
    /// does.
    pub(in crate::app) fn queue_attachments(&mut self, queued: QueuedAttachments) {
        if queued.previews.is_empty() && queued.views.is_empty() {
            return;
        }
        self.chat.queued_images.push_back(queued);
        while self.chat.queued_images.len() > MAX_QUEUED_MESSAGES {
            self.chat.queued_images.pop_front();
        }
    }

    /// What was queued for a message reading `text`, once.
    pub(in crate::app) fn take_queued(&mut self, text: &str) -> Option<QueuedAttachments> {
        let at = (self.chat.queued_images.iter()).position(|queued| queued.text == text)?;
        self.chat.queued_images.remove(at)
    }

    /// The attachments of the oldest message still sending were stored
    /// as `stored`: it now knows their upload ids.
    pub(in crate::app) fn attachments_stored(&mut self, stored: &[AttachmentView]) {
        self.settle_upload(stored, |view, stored| AttachmentView {
            preview: view.preview.clone(),
            local_path: stored
                .local_path
                .clone()
                .or_else(|| view.local_path.clone()),
            state: UploadState::Stored,
            ..stored.clone()
        });
    }

    /// The attachments of the oldest message still sending, `sent`,
    /// could not be stored, for `reason`.
    pub(in crate::app) fn attachments_failed(&mut self, sent: &[AttachmentView], reason: &str) {
        self.settle_upload(sent, |view, _| AttachmentView {
            state: UploadState::Failed(reason.to_string()),
            ..view.clone()
        });
    }

    /// Settle the oldest message, shown or queued, whose attachments
    /// still sending are `sent`.
    fn settle_upload(
        &mut self,
        sent: &[AttachmentView],
        settle: impl Fn(&AttachmentView, &AttachmentView) -> AttachmentView,
    ) {
        let shown = self
            .messages
            .iter_mut()
            .find(|message| awaits(message.attachments(), sent));
        if let Some(message) = shown {
            let views = settled(message.attachments(), sent, settle);
            message.set_attachments(file_captions(&views), views);
            return;
        }
        let queued =
            (self.chat.queued_images.iter_mut()).find(|queued| awaits(&queued.views, sent));
        if let Some(queued) = queued {
            queued.views = settled(&queued.views, sent, settle);
        }
    }
}
