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
//! - The local copy is the one delivered. aura-api's copy ([`UploadApi`],
//!   `durable`) is the durable one: read when the local copy is gone, and
//!   compared with it before an upload is forwarded, so a local copy that
//!   was changed afterwards is never passed on.
//! - A file has no size limit (the user's decision; see
//!   `aura_core_types::attachments`), so a file is never held whole in
//!   memory here: it is copied from disk to disk a step at a time
//!   ([`UploadStore::put_file`], [`place_file_in_workspace`]) and goes to
//!   aura-api in parts. Only what is at most [`MAX_IN_MEMORY_BYTES`] is
//!   ever read into memory ([`UploadStore::read`]).
//!
//! ## Failure modes
//!
//! Every error names the path or file it is about. File work runs on the
//! blocking pool under [`IO_TIMEOUT`], plus a second for every MiB a copy
//! moves, so a hung disk can't stall a turn and a big file has time. A
//! copy that fails or runs out of time removes what it wrote.
//! Without a ZID sign-in nothing is copied to aura-api; a failed copy is
//! returned for the caller to show, and the local copy still serves.

mod api;
mod durable;
mod error;
mod receive;
#[cfg(test)]
mod tests;
mod write;

pub use api::{
    PublishedMedia, SignIn, UploadApi, API_TIMEOUT, CONNECT_TIMEOUT, MAX_MEDIA_BYTES, PART_BYTES,
};
pub use durable::ApiCopy;
pub use error::UploadError;
pub use receive::{IncomingPart, Received};

use aura_core_types::attachments::{
    check_limits, dedupe_names, is_sanitized, sanitize_file_name, AttachmentKind, AttachmentRef,
    AttachmentSize, UploadId, UPLOADS_DIR,
};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Longest the file work of a small upload may take. A file copied from
/// disk gets a second more for every MiB (`write::timeout_for`).
pub const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// Largest upload [`UploadStore::read`] loads whole into memory: 10 MiB.
///
/// This is NOT a limit on uploads, which have none (the user's decision;
/// see `aura_core_types::attachments`). It only says which way an upload
/// is handled: one this small may be read into memory (an image for the
/// model, a file sent inline to a node that takes no parts); a larger one
/// is only ever moved as a file ([`UploadStore::ensure_local`],
/// [`place_file_in_workspace`]). Raising it grows the app's memory by the
/// size of what it reads; it never needs raising to accept a bigger file.
pub const MAX_IN_MEMORY_BYTES: u64 = 10 * 1024 * 1024;

/// Where the bytes of an attachment to stage are.
#[derive(Debug, Clone, Copy)]
pub enum UploadData<'a> {
    /// In memory: an image, or anything small
    Bytes(&'a [u8]),
    /// In a file on this computer, of any size: it is copied from there in
    /// steps, never read whole
    File {
        /// Where it is
        path: &'a Path,
        /// Its size as the sender saw it; the size recorded is what was
        /// copied
        bytes: u64,
    },
}

impl UploadData<'_> {
    /// Its size in bytes, as the sender gave it.
    #[must_use]
    pub const fn len(&self) -> u64 {
        match self {
            Self::Bytes(data) => data.len() as u64,
            Self::File { bytes, .. } => *bytes,
        }
    }

    /// Whether there is nothing in it.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One attachment to stage: what the user picked, with its bytes or the
/// file they are in.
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
    /// The bytes, or where they are
    pub data: UploadData<'a>,
}

/// The app's copy of every upload: `<root>/<upload id>/<name>`. Prompts
/// and the record keep [`AttachmentRef`]s into it. With an [`UploadApi`]
/// ([`UploadStore::with_api`]) each upload is also copied to aura-api
/// ([`UploadStore::copy_to_api`]), which keeps the durable copy, and
/// what isn't here is read from there.
#[derive(Debug, Clone)]
pub struct UploadStore {
    root: PathBuf,
    api: Option<UploadApi>,
}

impl UploadStore {
    /// A store kept in `root` (created on the first write), on this
    /// computer only.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            api: None,
        }
    }

    /// This store, with its durable copies kept by `api`.
    #[must_use]
    pub fn with_api(mut self, api: Option<UploadApi>) -> Self {
        self.api = api;
        self
    }

    /// The aura-api it copies uploads to, if any.
    #[must_use]
    pub fn api(&self) -> Option<&UploadApi> {
        self.api.as_ref()
    }

    /// The folder it keeps uploads in.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Stage one message's `attachments` under a new upload made at
    /// `now_ms`, after checking them against the limits as a whole (how
    /// many; a file's size is never a reason to refuse it). Names are
    /// sanitized and repeats numbered. They are written here only;
    /// [`Self::copy_to_api`] and [`Self::copy_file_to_api`] make the
    /// durable copies.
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
        let upload_id = UploadId::generate(now_ms);
        let mut refs = Vec::with_capacity(attachments.len());
        for (attachment, name) in attachments.iter().zip(names) {
            let mut reference = AttachmentRef {
                upload_id: upload_id.clone(),
                name,
                media_type: attachment.media_type.to_string(),
                kind: attachment.kind,
                bytes: attachment.data.len(),
                label: attachment.label,
            };
            match attachment.data {
                UploadData::Bytes(data) => {
                    self.put(&reference, data).await?;
                }
                UploadData::File { path, .. } => {
                    // The file as it is now, not as it was when picked.
                    reference.bytes = self.put_file(&reference, path).await?.1;
                }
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
        write::blocking(&self.root, IO_TIMEOUT, move || {
            write::confined(&root, &reference, &data)
        })
        .await
    }

    /// Copy the file at `source` in as `reference`'s file, a step at a
    /// time, so a file of any size costs no memory. Returns where it is
    /// and how many bytes it has.
    ///
    /// # Errors
    /// See [`UploadError`]; a `source` that isn't a regular file is one.
    pub async fn put_file(
        &self,
        reference: &AttachmentRef,
        source: &Path,
    ) -> Result<(PathBuf, u64), UploadError> {
        copy_confined(self.root.clone(), reference, source).await
    }

    pub(super) async fn read_local(
        &self,
        reference: &AttachmentRef,
    ) -> Result<Vec<u8>, UploadError> {
        let path = self.path_of(reference)?;
        let read = path.clone();
        let data = write::blocking(&path, IO_TIMEOUT, move || write::read_bounded(&read)).await?;
        if data.len() as u64 != reference.bytes {
            return Err(size_differs(&path));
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
        write::blocking(&self.root, IO_TIMEOUT, move || {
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

    pub(super) fn path_of(&self, reference: &AttachmentRef) -> Result<PathBuf, UploadError> {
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
    write::blocking(&root, IO_TIMEOUT, move || {
        let root = write::workspace_root(&workspace)?;
        write::confined(&root, &reference, &data)
    })
    .await
}

/// Copy the file at `source` (the upload store's copy) to `reference`'s
/// place in `workspace`, as [`place_in_workspace`] writes bytes there,
/// but a step at a time: a file of any size costs no memory. Returns the
/// path written.
///
/// # Errors
/// As [`place_in_workspace`]; also when `source` isn't the size
/// `reference` records, in which case nothing is left in the workspace.
pub async fn place_file_in_workspace(
    workspace: &Path,
    reference: &AttachmentRef,
    source: &Path,
) -> Result<PathBuf, UploadError> {
    let uploads = workspace.join(UPLOADS_DIR);
    let workspace = workspace.to_path_buf();
    let root = write::blocking(&uploads, IO_TIMEOUT, move || {
        write::workspace_root(&workspace)
    })
    .await?;
    let (path, copied) = copy_confined(root, reference, source).await?;
    if copied != reference.bytes {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(size_differs(source));
    }
    Ok(path)
}

/// Copy `source` to `reference`'s file under the uploads folder `root`,
/// within the time its size allows ([`write::timeout_for`]).
async fn copy_confined(
    root: PathBuf,
    reference: &AttachmentRef,
    source: &Path,
) -> Result<(PathBuf, u64), UploadError> {
    let size = tokio::fs::metadata(source)
        .await
        .map_err(|e| UploadError::io(source, e))?
        .len();
    let limit = write::timeout_for(size.max(reference.bytes));
    let deadline = Instant::now() + limit;
    let reference = reference.clone();
    let from = source.to_path_buf();
    // The copy stops itself at the deadline and removes what it wrote;
    // the wait is a little longer, for a disk that hangs inside one step.
    let wait = limit.saturating_add(Duration::from_secs(5));
    write::blocking(source, wait, move || {
        write::confined_copy(&root, &reference, &from, deadline)
    })
    .await
}

/// The error for a stored file that isn't the size its reference has.
fn size_differs(path: &Path) -> UploadError {
    UploadError::io(
        path,
        io::Error::new(
            io::ErrorKind::InvalidData,
            "attachment size differs from record",
        ),
    )
}

/// The sanitized, unique names of one message's `attachments`, once they
/// pass the limits.
fn message_names(attachments: &[NewAttachment<'_>]) -> Result<Vec<String>, UploadError> {
    let sizes: Vec<AttachmentSize<'_>> = attachments
        .iter()
        .map(|a| AttachmentSize {
            kind: a.kind,
            name: a.name,
            bytes: a.data.len(),
        })
        .collect();
    check_limits(&sizes)?;
    let names: Vec<String> = attachments
        .iter()
        .map(|a| sanitize_file_name(a.name))
        .collect();
    Ok(dedupe_names(&names))
}
