//! What the user attached to a message: the images, drawn as
//! thumbnails, and the files, drawn as chips, under its text.

use super::Message;
use crate::components::image_preview::ImagePreview;
use aura_ui::events::AttachmentView;
use std::sync::Arc;

/// A message's attachments, as the chat draws them.
#[derive(Debug, Clone, Default)]
pub(super) struct Attached {
    /// Image thumbnails
    images: Vec<Arc<ImagePreview>>,
    /// Chips of the files and of images without a thumbnail, such as
    /// `[file 1] report.pdf · 120 KB`
    files: Vec<String>,
    /// Every attachment as sent, images and files alike, for a front
    /// end that draws them itself
    views: Vec<AttachmentView>,
}

impl Message {
    /// The message with `images` drawn under its text.
    #[must_use]
    pub fn with_images(mut self, images: Vec<Arc<ImagePreview>>) -> Self {
        self.attached.images = images;
        self.touch();
        self
    }

    /// Images attached to the message.
    #[must_use]
    pub fn images(&self) -> &[Arc<ImagePreview>] {
        &self.attached.images
    }

    /// The message with a chip under its text for each of `files`.
    #[must_use]
    pub fn with_files(mut self, files: Vec<String>) -> Self {
        self.attached.files = files;
        self.touch();
        self
    }

    /// The chips of the files attached to the message.
    #[must_use]
    pub fn files(&self) -> &[String] {
        &self.attached.files
    }

    /// The message carrying `views`, its attachments as sent. The
    /// terminal draws [`Self::images`] and [`Self::files`]; a front end
    /// that draws the chat itself draws these.
    #[must_use]
    pub fn with_attachments(mut self, views: Vec<AttachmentView>) -> Self {
        self.attached.views = views;
        self.touch();
        self
    }

    /// The attachments the message was sent with.
    #[must_use]
    pub fn attachments(&self) -> &[AttachmentView] {
        &self.attached.views
    }

    /// Show `views` as the message's attachments now, with `files` the
    /// terminal's chips for them, as when their upload state changes.
    pub fn set_attachments(&mut self, files: Vec<String>, views: Vec<AttachmentView>) {
        self.attached.files = files;
        self.attached.views = views;
        self.touch();
    }
}
