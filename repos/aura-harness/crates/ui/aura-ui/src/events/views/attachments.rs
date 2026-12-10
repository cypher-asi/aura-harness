//! Files and images attached to a user message: what the input sends
//! ([`Attachment`]) and what the chat shows ([`AttachmentView`]).

pub use aura_core_types::attachments::AttachmentKind;
use aura_core_types::attachments::{AttachmentRef, UploadId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// A file or image the user attached to a message, with its bytes.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Attachment {
    /// Image (shown to the model) or file (put in the agent's workspace)
    pub kind: AttachmentKind,
    /// File name as picked; sanitized when it is stored
    pub name: String,
    /// MIME type: `image/png`, `image/jpeg`, `image/gif` or `image/webp`
    /// for an image, else the file's (or `application/octet-stream`)
    pub media_type: String,
    /// The bytes, shared so the event can be cloned cheaply
    pub data: Arc<[u8]>,
    /// Number of its chip in the message's text (`[image 2]`)
    pub label: usize,
}

impl Attachment {
    /// Size in bytes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.data.len()
    }

    /// Its chip in the message's text: `[image N]` or `[file N]`.
    #[must_use]
    pub fn chip(&self) -> String {
        self.kind.chip(self.label)
    }
}

impl std::fmt::Debug for Attachment {
    // The data is megabytes; logging it would bury everything else.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attachment")
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("bytes", &self.data.len())
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// Where an attachment of a sent message stands: the chat shows it on
/// the attachment's chip. Never saved: a message read back from history
/// was stored long ago.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UploadState {
    /// Sent with its message and not stored yet
    Pending,
    /// Stored in the upload store, for the agent to read
    #[default]
    Stored,
    /// It could not be stored, for this reason; the message went
    /// without it
    Failed(String),
}

/// How storing the attachments of a message went, for its chat.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UploadOutcome {
    /// They were stored as these, in the order they were sent
    Stored(Vec<AttachmentView>),
    /// They could not be stored, and the message went without them
    Failed {
        /// What was sent, in order
        attachments: Vec<AttachmentView>,
        /// Why, for the user
        reason: String,
    },
}

/// An attachment as a sent message in the chat shows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentView {
    /// The upload it was stored as; `None` for one shown before it was
    /// stored. With its name, what tells it from the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_id: Option<UploadId>,
    /// Image or file
    pub kind: AttachmentKind,
    /// Its stored (sanitized) name
    pub name: String,
    /// MIME type
    pub media_type: String,
    /// Size in bytes
    pub bytes: u64,
    /// Number of its chip in the message's text, or 0
    #[serde(default)]
    pub label: usize,
    /// Where the agent finds it, relative to its workspace
    pub workspace_path: String,
    /// The app's own copy, when it still has it
    #[serde(skip)]
    pub local_path: Option<PathBuf>,
    /// An image's bytes, for its thumbnail, when they were read
    #[serde(skip)]
    pub preview: Option<Arc<[u8]>>,
    /// Whether it was stored yet
    #[serde(skip)]
    pub state: UploadState,
}

impl AttachmentView {
    /// `attachment` as the message it is sent with shows it before it is
    /// stored: no upload id or workspace path yet, pending, and an
    /// image's bytes kept for its thumbnail.
    #[must_use]
    pub fn unsent(attachment: &Attachment) -> Self {
        Self {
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
            state: UploadState::Pending,
        }
    }

    /// Whether it is still waiting to be stored.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.state == UploadState::Pending
    }
}

impl From<&AttachmentRef> for AttachmentView {
    fn from(reference: &AttachmentRef) -> Self {
        Self {
            upload_id: Some(reference.upload_id.clone()),
            kind: reference.kind,
            name: reference.name.clone(),
            media_type: reference.media_type.clone(),
            bytes: reference.bytes,
            label: reference.label,
            workspace_path: reference.workspace_path(),
            local_path: None,
            preview: None,
            state: UploadState::Stored,
        }
    }
}

impl std::fmt::Debug for AttachmentView {
    // The preview is megabytes; show its size only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentView")
            .field("upload_id", &self.upload_id)
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("bytes", &self.bytes)
            .field("label", &self.label)
            .field("workspace_path", &self.workspace_path)
            .field("local_path", &self.local_path)
            .field("preview", &self.preview.as_ref().map(|p| p.len()))
            .field("state", &self.state)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_types::attachments::UploadId;

    #[test]
    fn a_view_comes_from_a_reference_and_round_trips_without_local_state() {
        let reference = AttachmentRef {
            upload_id: UploadId::parse("1-abcdef").unwrap(),
            name: "a.pdf".to_string(),
            media_type: "application/pdf".to_string(),
            kind: AttachmentKind::File,
            bytes: 10,
            label: 2,
        };
        let mut view = AttachmentView::from(&reference);
        assert_eq!(view.workspace_path, ".aura/uploads/1-abcdef/a.pdf");
        view.local_path = Some(PathBuf::from("/tmp/x"));
        view.preview = Some(Arc::from(vec![1_u8; 4]));
        let json = serde_json::to_string(&view).unwrap();
        let back: AttachmentView = serde_json::from_str(&json).unwrap();
        assert_eq!(back.local_path, None);
        assert_eq!(back.preview, None);
        assert_eq!(back.name, "a.pdf");
        assert_eq!(back.label, 2);
        assert_eq!(back.upload_id, Some(reference.upload_id.clone()));
        let old: AttachmentView = serde_json::from_str(
            r#"{"kind":"file","name":"a","media_type":"text/plain","bytes":1,"workspace_path":"a"}"#,
        )
        .unwrap();
        assert_eq!(old.upload_id, None, "a view saved before ids were kept");
        assert_eq!(old.state, UploadState::Stored, "history is never pending");
        assert!(format!("{view:?}").contains("preview: Some(4)"));
    }

    #[test]
    fn attachment_debug_hides_the_data() {
        let attachment = Attachment {
            kind: AttachmentKind::Image,
            name: "a.png".to_string(),
            media_type: "image/png".to_string(),
            data: Arc::from(vec![7_u8; 1000]),
            label: 1,
        };
        let debug = format!("{attachment:?}");
        assert!(debug.contains("bytes: 1000"));
        assert!(!debug.contains("7, 7"));
        assert_eq!(attachment.chip(), "[image 1]");
    }

    #[test]
    fn an_unsent_view_is_pending_and_keeps_an_images_bytes() {
        let image = Attachment {
            kind: AttachmentKind::Image,
            name: "a.png".to_string(),
            media_type: "image/png".to_string(),
            data: Arc::from(vec![7_u8; 10]),
            label: 1,
        };
        let view = AttachmentView::unsent(&image);
        assert!(view.is_pending());
        assert_eq!(view.bytes, 10);
        assert_eq!(view.preview.as_deref(), Some(&[7_u8; 10][..]));
        let file = Attachment {
            kind: AttachmentKind::File,
            ..image
        };
        assert_eq!(AttachmentView::unsent(&file).preview, None);
    }
}
