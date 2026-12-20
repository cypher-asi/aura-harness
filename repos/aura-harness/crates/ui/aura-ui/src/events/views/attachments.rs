//! Files and images attached to a user message: what the input sends
//! ([`Attachment`]) and what the chat shows ([`AttachmentView`]).

pub use aura_core_types::attachments::AttachmentKind;
use aura_core_types::attachments::{AttachmentRef, UploadId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where an attachment's bytes are until its message is stored.
///
/// Files have no size limit (the user's decision; see
/// `aura_core_types::attachments`), so a file is never read into the UI:
/// it is named by its path and copied from disk when its message is
/// stored. Only what is small or has no file (an image the model sees,
/// anything pasted) is carried as bytes.
///
/// A [`Self::File`] never serializes and is never deserialized: over a
/// network a path would name a file on the other side, so a client can't
/// make a hub read one of the hub's own files.
#[derive(Clone, PartialEq, Eq)]
pub enum AttachmentData {
    /// Bytes in memory, shared so the event can be cloned cheaply
    Bytes(Arc<[u8]>),
    /// A file on this computer, copied from there when the message is
    /// stored
    File {
        /// Where it is
        path: PathBuf,
        /// Its size when it was attached
        bytes: u64,
    },
}

impl AttachmentData {
    /// Size in bytes.
    #[must_use]
    pub fn len(&self) -> u64 {
        match self {
            Self::Bytes(data) => data.len() as u64,
            Self::File { bytes, .. } => *bytes,
        }
    }

    /// Whether there is nothing in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes, when they are in memory.
    #[must_use]
    pub const fn as_bytes(&self) -> Option<&Arc<[u8]>> {
        match self {
            Self::Bytes(data) => Some(data),
            Self::File { .. } => None,
        }
    }

    /// The file it is copied from, when it is one on this computer.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Bytes(_) => None,
            Self::File { path, .. } => Some(path),
        }
    }
}

impl std::fmt::Debug for AttachmentData {
    // The bytes are megabytes; say how many there are.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bytes(data) => write!(f, "Bytes({})", data.len()),
            Self::File { path, bytes } => f
                .debug_struct("File")
                .field("path", path)
                .field("bytes", bytes)
                .finish(),
        }
    }
}

impl From<Vec<u8>> for AttachmentData {
    fn from(data: Vec<u8>) -> Self {
        Self::Bytes(data.into())
    }
}

impl From<&[u8]> for AttachmentData {
    fn from(data: &[u8]) -> Self {
        Self::Bytes(data.into())
    }
}

impl From<Arc<[u8]>> for AttachmentData {
    fn from(data: Arc<[u8]>) -> Self {
        Self::Bytes(data)
    }
}

impl Serialize for AttachmentData {
    // Bytes keep the shape they always had on the wire; a path is refused.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Bytes(data) => data.serialize(serializer),
            Self::File { .. } => Err(serde::ser::Error::custom(
                "a file attached by its path stays on this computer",
            )),
        }
    }
}

impl<'de> Deserialize<'de> for AttachmentData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Arc::<[u8]>::deserialize(deserializer).map(Self::Bytes)
    }
}

/// A file or image the user attached to a message, with its bytes or
/// where they are.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Attachment {
    /// Image (shown to the model) or file (put in the agent's workspace)
    pub kind: AttachmentKind,
    /// File name as picked; sanitized when it is stored
    pub name: String,
    /// MIME type: `image/png`, `image/jpeg`, `image/gif` or `image/webp`
    /// for an image, else the file's (or `application/octet-stream`)
    pub media_type: String,
    /// The bytes, or the file they are copied from
    pub data: AttachmentData,
    /// Number of its chip in the message's text (`[image 2]`)
    pub label: usize,
}

impl Attachment {
    /// Size in bytes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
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
            .field("from_file", &self.data.path().is_some())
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
            bytes: attachment.bytes(),
            label: attachment.label,
            workspace_path: String::new(),
            local_path: None,
            preview: (attachment.kind == AttachmentKind::Image)
                .then(|| attachment.data.as_bytes().cloned())
                .flatten(),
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
            data: vec![7_u8; 1000].into(),
            label: 1,
        };
        let debug = format!("{attachment:?}");
        assert!(debug.contains("bytes: 1000"));
        assert!(!debug.contains("7, 7"));
        assert_eq!(attachment.chip(), "[image 1]");
    }

    fn by_path(bytes: u64) -> Attachment {
        Attachment {
            kind: AttachmentKind::File,
            name: "disk.img".to_string(),
            media_type: "application/octet-stream".to_string(),
            data: AttachmentData::File {
                path: PathBuf::from("/home/user/disk.img"),
                bytes,
            },
            label: 1,
        }
    }

    #[test]
    fn a_file_by_path_knows_its_size_without_its_bytes() {
        let big = by_path(300 * 1024 * 1024);
        assert_eq!(big.bytes(), 300 * 1024 * 1024);
        assert_eq!(big.data.as_bytes(), None);
        assert_eq!(big.data.path(), Some(Path::new("/home/user/disk.img")));
        let view = AttachmentView::unsent(&big);
        assert!(view.is_pending());
        assert_eq!(view.bytes, 300 * 1024 * 1024);
        assert_eq!(view.preview, None);
        let debug = format!("{big:?}");
        assert!(debug.contains("from_file: true"), "{debug}");
        assert!(!debug.contains("/home/user"), "{debug}");
    }

    #[test]
    fn a_path_never_serializes_and_bytes_keep_their_shape() {
        // A path would name a file on whoever reads it.
        assert!(serde_json::to_string(&by_path(1)).is_err());
        let bytes = Attachment {
            data: vec![1_u8, 2, 3].into(),
            ..by_path(0)
        };
        let json = serde_json::to_value(&bytes).unwrap();
        assert_eq!(json["data"], serde_json::json!([1, 2, 3]));
        let back: Attachment = serde_json::from_value(json).unwrap();
        assert_eq!(back, bytes);
        // Nothing a peer sends reads as a path.
        for data in [
            serde_json::json!({"path": "/etc/passwd", "bytes": 1}),
            serde_json::json!({"File": {"path": "/etc/passwd", "bytes": 1}}),
            serde_json::json!("/etc/passwd"),
        ] {
            let mut sent = serde_json::to_value(&bytes).unwrap();
            sent["data"] = data;
            assert!(serde_json::from_value::<Attachment>(sent).is_err());
        }
    }

    #[test]
    fn an_unsent_view_is_pending_and_keeps_an_images_bytes() {
        let image = Attachment {
            kind: AttachmentKind::Image,
            name: "a.png".to_string(),
            media_type: "image/png".to_string(),
            data: vec![7_u8; 10].into(),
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
