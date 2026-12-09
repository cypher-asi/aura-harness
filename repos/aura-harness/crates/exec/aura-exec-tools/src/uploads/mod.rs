//! Where the bytes of a message's attachments are written: the app's
//! upload store, and the agent's workspace under
//! [`UPLOADS_DIR`](aura_core_types::attachments::UPLOADS_DIR).
//!
//! ## Invariants
//!
//! - Every file goes to `<root>/<upload id>/<name>`, where the upload id
//!   is an [`UploadId`] and the name is what
//!   [`sanitize_file_name`](aura_core_types::attachments::sanitize_file_name)
//!   returns: each is one plain path component.
//! - Before a write, the upload's folder is checked to be a real folder
//!   (not a symlink) whose canonical parent is the canonical root, and in
//!   a workspace, the canonical root is checked to sit under the canonical
//!   workspace. A symlinked `.aura`, `uploads` or upload folder can't
//!   redirect a write.
//! - A file is written to a temporary name beside it and renamed into
//!   place, so a symlink left at the target is replaced, never followed.
//! - The workspace's uploads folder holds a `.gitignore` of `*`, so
//!   committing the workspace never commits uploads.
//! - An image in the app's store may have a thumbnail beside it,
//!   `.<name>.thumb.png` ([`UploadStore::put_thumbnail`]), written with
//!   the same checks. The original is never replaced by it.
//!
//! ## Failure modes
//!
//! Every error names the path or file it is about. File work runs on the
//! blocking pool under [`IO_TIMEOUT`], so a hung disk can't stall a turn.

mod blob;
mod provision;
pub use provision::provision_private_blob;
#[cfg(test)]
mod tests;
mod write;

use aura_core_types::attachments::{
    check_limits, dedupe_names, is_sanitized, sanitize_file_name, AttachmentKind,
    AttachmentLimitError, AttachmentRef, AttachmentSize, UploadId, MAX_FILE_BYTES, UPLOADS_DIR,
};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Longest any upload's file work may take.
pub const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// Largest file [`UploadStore::read`] reads.
const MAX_READ_BYTES: u64 = MAX_FILE_BYTES;

/// Why an attachment could not be stored or read.
#[derive(Debug, thiserror::Error)]
pub enum UploadError {
    /// A private Blob operation failed (never includes credentials or response bodies).
    #[error("private Blob: {0}")]
    Blob(&'static str),
    /// Vercel Blob turned a request away
    #[error(
        "private Blob: {request} rejected (HTTP {status}{})",
        code.as_deref().map(|code| format!(", {code}")).unwrap_or_default()
    )]
    BlobRejected {
        /// `PUT` or `GET`
        request: &'static str,
        /// The HTTP status
        status: u16,
        /// Vercel's error code, when it gave one
        code: Option<String>,
    },
    /// The message's attachments break a limit
    #[error(transparent)]
    Limit(#[from] AttachmentLimitError),
    /// Reading or writing a file failed
    #[error("{}: {source}", path.display())]
    Io {
        /// The file or folder
        path: PathBuf,
        /// What failed
        source: io::Error,
    },
    /// The target folder resolves outside where uploads go
    #[error("{} leads outside the uploads folder", path.display())]
    Escape {
        /// The folder that leads out
        path: PathBuf,
    },
    /// A name that is not one plain file name
    #[error("{name:?} is not a plain file name")]
    BadName {
        /// The name as received
        name: String,
    },
    /// A stored file is bigger than any attachment may be
    #[error("{} is larger than an attachment may be", path.display())]
    TooLarge {
        /// The file
        path: PathBuf,
    },
    /// The file work took longer than [`IO_TIMEOUT`]
    #[error("{} took too long to write or read", path.display())]
    TimedOut {
        /// The file or folder
        path: PathBuf,
    },
}

impl UploadError {
    pub(crate) fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

fn missing(error: &UploadError) -> bool {
    matches!(error, UploadError::Io { source, .. } if source.kind() == io::ErrorKind::NotFound)
}

/// One attachment to stage: what the user picked, with its bytes.
#[derive(Debug, Clone, Copy)]
pub struct NewAttachment<'a> {
    /// Name as picked; it is sanitized and made unique in its message
    pub name: &'a str,
    /// MIME type
    pub media_type: &'a str,
    /// Image or file
    pub kind: AttachmentKind,
    /// Number of its chip in the message's text, or 0
    pub label: usize,
    /// The bytes
    pub data: &'a [u8],
}

/// The app's copy of every upload: `<root>/<upload id>/<name>`. Prompts
/// and the record keep [`AttachmentRef`]s into it. A hub store
/// ([`UploadStore::private`]) also puts each upload in the Vercel Blob
/// store its token names, and reads from there what isn't here.
#[derive(Debug, Clone)]
pub struct UploadStore {
    root: PathBuf,
    blob: Option<std::sync::Arc<BlobCell>>,
    env_token: Option<BlobToken>,
}

type BlobCell = tokio::sync::OnceCell<blob::Blob>;

/// A Vercel Blob read-write token (`BLOB_READ_WRITE_TOKEN`), held in
/// memory only. Its `Debug` never shows it.
#[derive(Clone)]
pub struct BlobToken(std::sync::Arc<zeroize::Zeroizing<String>>);

impl BlobToken {
    /// Hold `token`.
    #[must_use]
    pub fn new(token: zeroize::Zeroizing<String>) -> Self {
        Self(std::sync::Arc::new(token))
    }
}

impl std::fmt::Debug for BlobToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlobToken(..)")
    }
}

/// Whether the store said once that it keeps uploads locally only.
static SAID_LOCAL_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl UploadStore {
    /// A store kept in `root` (created on the first write).
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            blob: None,
            env_token: None,
        }
    }

    /// Hub store: each upload also goes to Vercel Blob, with the token in
    /// `private-blob.token` beside the uploads directory or, without that
    /// file, the one [`Self::with_token`] gives. With neither, uploads are
    /// kept here only.
    #[must_use]
    pub fn private(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            root,
            blob: Some(Default::default()),
            env_token: None,
        }
    }

    /// This store, using `token` (`BLOB_READ_WRITE_TOKEN`) when the hub
    /// has no `private-blob.token` file.
    #[must_use]
    pub fn with_token(mut self, token: Option<BlobToken>) -> Self {
        self.env_token = token;
        self
    }

    /// The Blob store, once a token for it is found. Without one, uploads
    /// stay local; the next call looks again, so a token provisioned
    /// later is used without a restart.
    async fn backend(&self) -> Result<Option<&blob::Blob>, UploadError> {
        let Some(cell) = &self.blob else {
            return Ok(None);
        };
        if let Some(blob) = cell.get() {
            return Ok(Some(blob));
        }
        let root = self.root.clone();
        let env_token = self.env_token.clone();
        let resolved = tokio::time::timeout(
            IO_TIMEOUT,
            tokio::task::spawn_blocking(move || {
                let token = env_token.as_ref().map(|token| token.0.as_str());
                blob::Blob::resolve(&root, token)
            }),
        )
        .await
        .map_err(|_| UploadError::Blob("token read timed out"))?
        .map_err(|_| UploadError::Blob("token read interrupted"))?
        .map_err(UploadError::Blob)?;
        let Some(blob) = resolved else {
            if !SAID_LOCAL_ONLY.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!(
                    root = %self.root.display(),
                    "No Vercel Blob token (BLOB_READ_WRITE_TOKEN or <data dir>/private-blob.token); attachments are kept on this computer only"
                );
            }
            return Ok(None);
        };
        // Another call may have set it first; both read the same token.
        let _ = cell.set(blob);
        Ok(cell.get())
    }

    /// The folder it keeps uploads in.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Stage one message's `attachments` under a new upload made at
    /// `now_ms`, after checking them against the limits as a whole.
    /// Names are sanitized and repeats numbered.
    ///
    /// # Errors
    /// [`UploadError::Limit`] when the message breaks a limit (nothing is
    /// written then), or the first write that failed.
    pub async fn stage_all(
        &self,
        now_ms: u64,
        attachments: &[NewAttachment<'_>],
    ) -> Result<Vec<AttachmentRef>, UploadError> {
        let names = message_names(attachments)?;
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let blob = self.backend().await?;
        let upload_id = UploadId::generate(now_ms);
        let mut refs = Vec::with_capacity(attachments.len());
        for (attachment, name) in attachments.iter().zip(names) {
            let reference = AttachmentRef {
                upload_id: upload_id.clone(),
                name,
                media_type: attachment.media_type.to_string(),
                kind: attachment.kind,
                bytes: attachment.data.len() as u64,
                label: attachment.label,
            };
            self.put(&reference, attachment.data).await?;
            if let Some(blob) = blob {
                blob.put(&reference, attachment.data).await?;
            }
            refs.push(reference);
        }
        Ok(refs)
    }

    /// Write `data` as `reference`'s file in the store.
    ///
    /// # Errors
    /// See [`UploadError`].
    pub async fn put(
        &self,
        reference: &AttachmentRef,
        data: &[u8],
    ) -> Result<PathBuf, UploadError> {
        let root = self.root.clone();
        let reference = reference.clone();
        let data = data.to_vec();
        write::blocking(&self.root, move || {
            write::confined(&root, &reference, &data)
        })
        .await
    }

    /// The bytes of `reference`'s file.
    ///
    /// # Errors
    /// [`UploadError::BadName`] for a name that isn't plain,
    /// [`UploadError::TooLarge`] for a file over any limit, or the read's
    /// error.
    pub async fn read(&self, reference: &AttachmentRef) -> Result<Vec<u8>, UploadError> {
        match self.read_local(reference).await {
            Err(err @ UploadError::Io { .. }) if missing(&err) => match self.backend().await? {
                Some(blob) => blob.get(reference).await?.ok_or(err),
                None => Err(err),
            },
            other => other,
        }
    }

    /// Confirm the immutable copy, or backfill it from a legacy local original.
    /// A local-only store just verifies the original is readable.
    ///
    /// # Errors
    /// Returns an error for missing, conflicting or unreadable originals or a Blob failure.
    pub async fn ensure_durable(&self, reference: &AttachmentRef) -> Result<(), UploadError> {
        let local = self.read_local(reference).await;
        let Some(blob) = self.backend().await? else {
            return local.map(drop);
        };
        let local = match local {
            Ok(bytes) => Some(bytes),
            Err(err) if missing(&err) => None,
            Err(err) => return Err(err),
        };
        match (local, blob.get(reference).await?) {
            (Some(local), Some(remote)) if local != remote => {
                Err(UploadError::Blob("immutable original differs"))
            }
            (_, Some(_)) => Ok(()),
            (Some(local), None) => blob.put(reference, &local).await,
            (None, None) => Err(UploadError::Blob("original not found")),
        }
    }

    async fn read_local(&self, reference: &AttachmentRef) -> Result<Vec<u8>, UploadError> {
        let path = self.path_of(reference)?;
        let read = path.clone();
        let data = write::blocking(&path, move || write::read_bounded(&read)).await?;
        if data.len() as u64 != reference.bytes {
            return Err(UploadError::io(
                &path,
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "attachment size differs from record",
                ),
            ));
        }
        Ok(data)
    }

    /// Where `reference`'s file is in the store, when it is there.
    #[must_use]
    pub fn local_path(&self, reference: &AttachmentRef) -> Option<PathBuf> {
        self.path_of(reference).ok().filter(|path| path.is_file())
    }

    /// Write `png` as the thumbnail of `reference`'s image, beside its
    /// original: `<root>/<upload id>/.<name>.thumb.png`. The original
    /// stays the full-quality copy; the thumbnail is what the chat shows
    /// inline. It never goes to a workspace.
    ///
    /// # Errors
    /// See [`UploadError`].
    pub async fn put_thumbnail(
        &self,
        reference: &AttachmentRef,
        png: &[u8],
    ) -> Result<PathBuf, UploadError> {
        let root = self.root.clone();
        let reference = reference.clone();
        let png = png.to_vec();
        write::blocking(&self.root, move || {
            let file = write::thumbnail_name(&reference.name);
            write::confined_as(&root, &reference, &file, &png)
        })
        .await
    }

    /// Where the thumbnail of `reference`'s image is in the store, when
    /// one was made: images stored before thumbnails were have none.
    #[must_use]
    pub fn local_thumbnail(&self, reference: &AttachmentRef) -> Option<PathBuf> {
        let original = self.path_of(reference).ok()?;
        let path = original.with_file_name(write::thumbnail_name(&reference.name));
        path.is_file().then_some(path)
    }

    fn path_of(&self, reference: &AttachmentRef) -> Result<PathBuf, UploadError> {
        if !is_sanitized(&reference.name) {
            return Err(UploadError::BadName {
                name: reference.name.clone(),
            });
        }
        Ok(self
            .root
            .join(reference.upload_id.as_str())
            .join(&reference.name))
    }
}

/// Write `data` as `reference`'s file in `workspace`, at
/// [`AttachmentRef::workspace_path`], creating the uploads folder and its
/// `.gitignore` as needed. Returns the path written.
///
/// # Errors
/// [`UploadError::Escape`] when the uploads folder resolves outside
/// `workspace`, else see [`UploadError`].
pub async fn place_in_workspace(
    workspace: &Path,
    reference: &AttachmentRef,
    data: &[u8],
) -> Result<PathBuf, UploadError> {
    let workspace = workspace.to_path_buf();
    let reference = reference.clone();
    let data = data.to_vec();
    let root = workspace.join(UPLOADS_DIR);
    write::blocking(&root, move || {
        let root = write::workspace_root(&workspace)?;
        write::confined(&root, &reference, &data)
    })
    .await
}

/// The sanitized, unique names of one message's `attachments`, once they
/// pass the limits.
fn message_names(attachments: &[NewAttachment<'_>]) -> Result<Vec<String>, UploadError> {
    let sizes: Vec<AttachmentSize<'_>> = attachments
        .iter()
        .map(|a| AttachmentSize {
            kind: a.kind,
            name: a.name,
            bytes: a.data.len() as u64,
        })
        .collect();
    check_limits(&sizes)?;
    let names: Vec<String> = attachments
        .iter()
        .map(|a| sanitize_file_name(a.name))
        .collect();
    Ok(dedupe_names(&names))
}
