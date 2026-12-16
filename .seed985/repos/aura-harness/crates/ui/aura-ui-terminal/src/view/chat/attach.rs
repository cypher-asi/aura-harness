//! A sent message's attachments, as the chat shows them.
//!
//! They come from the message's [`AttachmentView`]s, what it was sent
//! with, never from the captions the terminal draws under it. An image
//! has no pixel size here: the front end reads it from the image's bytes
//! off its window thread.

use crate::events::{AttachmentKind, AttachmentView, UploadState};
use aura_core_types::attachments::{format_size, UploadId};
use std::path::PathBuf;
use std::sync::Arc;

/// What tells one attachment from another across frames: its upload and
/// its name. One shown before it was stored has no upload yet.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AttachmentKey {
    pub upload_id: Option<UploadId>,
    pub name: String,
}

/// One attachment of a sent message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentItem {
    pub key: AttachmentKey,
    pub kind: AttachmentKind,
    /// Its place among the message's attachments, which a click on it
    /// names
    pub index: usize,
    /// Number of its chip in the message's text (`[image 2]`), or 0
    pub label: usize,
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
    /// The app's own copy, when it still has it
    pub local_path: Option<PathBuf>,
    /// An image's bytes, for its thumbnail, when they were read
    pub preview: Option<Arc<[u8]>>,
    /// Whether it was stored yet, which its chip shows
    pub state: UploadState,
}

impl AttachmentItem {
    /// The item of `view`, the message's attachment number `index`.
    #[must_use]
    pub fn of(index: usize, view: &AttachmentView) -> Self {
        Self {
            key: AttachmentKey {
                upload_id: view.upload_id.clone(),
                name: view.name.clone(),
            },
            kind: view.kind,
            index,
            label: view.label,
            name: view.name.clone(),
            media_type: view.media_type.clone(),
            bytes: view.bytes,
            local_path: view.local_path.clone(),
            preview: view.preview.clone(),
            state: view.state.clone(),
        }
    }

    /// Its chip in the message's text, `[file 2]`, when it has one.
    #[must_use]
    pub fn chip(&self) -> Option<String> {
        (self.label > 0).then(|| self.kind.chip(self.label))
    }

    /// Its size as read: `120 KB`.
    #[must_use]
    pub fn size(&self) -> String {
        format_size(self.bytes)
    }

    /// Whether it is an image whose thumbnail can be drawn. One that
    /// failed shows as a card that says so.
    #[must_use]
    pub fn has_thumbnail(&self) -> bool {
        self.kind == AttachmentKind::Image
            && self.preview.is_some()
            && !matches!(self.state, UploadState::Failed(_))
    }

    /// Where its upload stands, for its chip: `sending…`, `failed` or
    /// nothing once stored.
    #[must_use]
    pub fn state_word(&self) -> Option<&'static str> {
        match self.state {
            UploadState::Pending => Some("sending\u{2026}"),
            UploadState::Failed(_) => Some("failed"),
            UploadState::Stored => None,
        }
    }
}

/// The items of `views`, in the order they were sent.
pub(crate) fn items(views: &[AttachmentView]) -> Vec<AttachmentItem> {
    views
        .iter()
        .enumerate()
        .map(|(index, view)| AttachmentItem::of(index, view))
        .collect()
}
