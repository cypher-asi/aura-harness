//! The durable copies of uploads, kept by aura-api: making them, reading
//! them back when the local copy is gone, and checking them before an
//! upload is passed on.
//!
//! An upload small enough for one request ([`PART_BYTES`]) is handled in
//! memory, as it always was. A larger one is only ever handled as a
//! file: sent and fetched in parts, and compared with aura-api's copy by
//! its SHA-256.

use super::api::Signed;
use super::{write, AttachmentRef, UploadError, UploadStore, IO_TIMEOUT, PART_BYTES};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// What [`UploadStore::copy_to_api`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiCopy {
    /// aura-api keeps a copy of each.
    Stored,
    /// Nobody is signed in to ZID, so they stay on this computer only.
    NotSignedIn,
    /// The store has no aura-api, so they stay on this computer only.
    NoApi,
}

/// Whether the store said once that, without a sign-in, uploads stay here.
static SAID_NOT_SIGNED_IN: AtomicBool = AtomicBool::new(false);

impl UploadStore {
    /// Copy each of `refs`, with its bytes in `data` (in the same order),
    /// to aura-api, which keeps the durable copy. For uploads held in
    /// memory; one that is a file goes with [`Self::copy_file_to_api`].
    ///
    /// # Errors
    /// The first copy that failed: aura-api unreachable, timed out, or
    /// refusing the sign-in or the file. Those before it are kept.
    pub async fn copy_to_api(
        &self,
        refs: &[AttachmentRef],
        data: &[&[u8]],
    ) -> Result<ApiCopy, UploadError> {
        let Some(api) = &self.api else {
            return Ok(ApiCopy::NoApi);
        };
        for (reference, bytes) in refs.iter().zip(data) {
            if api.put(reference, bytes).await? == Signed::NotSignedIn {
                say_not_signed_in();
                return Ok(ApiCopy::NotSignedIn);
            }
            copied(reference);
        }
        Ok(ApiCopy::Stored)
    }

    /// Copy `reference`'s file in the store to aura-api, read from disk:
    /// whole when it fits one request, else in parts, so a file of any
    /// size costs one part of memory. It takes as long as the file is
    /// big; run it where nothing waits on it.
    ///
    /// # Errors
    /// As [`Self::copy_to_api`], or the local copy can't be read.
    pub async fn copy_file_to_api(
        &self,
        reference: &AttachmentRef,
    ) -> Result<ApiCopy, UploadError> {
        let Some(api) = &self.api else {
            return Ok(ApiCopy::NoApi);
        };
        let path = self.path_of(reference)?;
        if api.put_file(reference, &path).await? == Signed::NotSignedIn {
            say_not_signed_in();
            return Ok(ApiCopy::NotSignedIn);
        }
        copied(reference);
        Ok(ApiCopy::Stored)
    }

    /// The bytes of `reference`'s file, whole in memory: the local copy,
    /// else aura-api's. For what must be in memory (an image for the
    /// model); a file is moved by its path instead
    /// ([`Self::ensure_local`]).
    ///
    /// # Errors
    /// [`UploadError::BadName`] for a name that isn't plain,
    /// [`UploadError::TooLarge`] for a file over
    /// [`MAX_IN_MEMORY_BYTES`](super::MAX_IN_MEMORY_BYTES), the read's
    /// error, or why aura-api's copy couldn't be read.
    pub async fn read(&self, reference: &AttachmentRef) -> Result<Vec<u8>, UploadError> {
        match self.read_local(reference).await {
            Err(err) if err.is_missing() => match &self.api {
                Some(api) if reference.bytes <= super::MAX_IN_MEMORY_BYTES => {
                    match api.get(reference).await? {
                        Signed::Done(Some(bytes)) => Ok(bytes),
                        Signed::Done(None) => Err(err),
                        Signed::NotSignedIn => Err(UploadError::NotSignedIn),
                    }
                }
                _ => Err(err),
            },
            other => other,
        }
    }

    /// Where `reference`'s file is in the store, once it is there: the
    /// local copy when it has the size the reference records, else
    /// aura-api's, fetched to disk part by part. Nothing is loaded into
    /// memory, so it serves a file of any size.
    ///
    /// # Errors
    /// A local copy of another size, no copy anywhere, nobody signed in
    /// to read aura-api's, or why it couldn't be fetched.
    pub async fn ensure_local(&self, reference: &AttachmentRef) -> Result<PathBuf, UploadError> {
        let path = self.path_of(reference)?;
        let missing = match local_size(&path).await {
            Ok(size) if size == reference.bytes => return Ok(path),
            Ok(_) => return Err(super::size_differs(&path)),
            Err(err) if err.is_missing() => err,
            Err(err) => return Err(err),
        };
        let Some(api) = &self.api else {
            return Err(missing);
        };
        let (root, of) = (self.root.clone(), reference.clone());
        let folder = write::blocking(&self.root, IO_TIMEOUT, move || {
            write::upload_folder(&root, &of)
        })
        .await?;
        let dest = folder.join(&reference.name);
        match api.fetch_file(reference, &dest).await? {
            Signed::Done(true) => Ok(dest),
            Signed::Done(false) => Err(missing),
            Signed::NotSignedIn => Err(UploadError::NotSignedIn),
        }
    }

    /// Before `reference` is passed on: check the local copy matches
    /// aura-api's, and give aura-api one when it has none. A local-only
    /// store just checks the local copy is there.
    ///
    /// The local copy is what is delivered, so when it is there, aura-api
    /// being unreachable or nobody being signed in is logged and doesn't
    /// stop it; a copy that differs from aura-api's always does.
    ///
    /// # Errors
    /// A local copy that differs from aura-api's or can't be read, or no
    /// copy anywhere.
    pub async fn ensure_durable(&self, reference: &AttachmentRef) -> Result<(), UploadError> {
        if reference.bytes > PART_BYTES {
            return self.ensure_durable_file(reference).await;
        }
        let local = self.read_local(reference).await;
        let Some(api) = &self.api else {
            return local.map(drop);
        };
        let local = match local {
            Ok(bytes) => Some(bytes),
            Err(err) if err.is_missing() => None,
            Err(err) => return Err(err),
        };
        let remote = api.get(reference).await;
        match (local, remote) {
            (Some(local), Ok(Signed::Done(Some(remote)))) if local != remote => Err(DIFFERS),
            (_, Ok(Signed::Done(Some(_)))) => Ok(()),
            (Some(local), Ok(Signed::Done(None))) => {
                if let Err(error) = api.put(reference, &local).await {
                    kept_here(reference, &error);
                }
                Ok(())
            }
            (Some(_), Ok(Signed::NotSignedIn)) => Ok(()),
            (Some(_), Err(error)) => {
                kept_here(reference, &error);
                Ok(())
            }
            (None, Ok(Signed::Done(None))) => Err(UploadError::Api("original not found")),
            (None, Ok(Signed::NotSignedIn)) => Err(UploadError::NotSignedIn),
            (None, Err(error)) => Err(error),
        }
    }

    /// [`Self::ensure_durable`] for a file too big for one request,
    /// without loading it: a local copy is compared with aura-api's by
    /// SHA-256; when aura-api has none, it is sent in the background (a
    /// forward doesn't wait minutes for it); a missing local copy is
    /// fetched back.
    async fn ensure_durable_file(&self, reference: &AttachmentRef) -> Result<(), UploadError> {
        let path = match self.ensure_local(reference).await {
            Ok(path) => path,
            Err(err) if err.is_missing() => return Err(UploadError::Api("original not found")),
            Err(err) => return Err(err),
        };
        let Some(api) = &self.api else {
            return Ok(());
        };
        match api.upload_manifest(reference).await {
            Ok(Signed::Done(Some(remote))) => {
                let limit = write::timeout_for(reference.bytes);
                let deadline = Instant::now() + limit;
                let hashed = path.clone();
                let (sha256, _) =
                    write::blocking(&path, limit, move || write::sha256_of(&hashed, deadline))
                        .await?;
                if sha256.eq_ignore_ascii_case(&remote.sha256) {
                    Ok(())
                } else {
                    Err(DIFFERS)
                }
            }
            Ok(Signed::Done(None)) => {
                self.copy_in_background(reference);
                Ok(())
            }
            Ok(Signed::NotSignedIn) => Ok(()),
            Err(error) => {
                kept_here(reference, &error);
                Ok(())
            }
        }
    }

    /// Send `reference`'s file to aura-api on a task of its own; a
    /// failure is logged, and the file stays on this computer.
    fn copy_in_background(&self, reference: &AttachmentRef) {
        let (store, reference) = (self.clone(), reference.clone());
        tokio::spawn(async move {
            if let Err(error) = store.copy_file_to_api(&reference).await {
                kept_here(&reference, &error);
            }
        });
    }
}

/// What a forward is refused with when the two copies differ.
const DIFFERS: UploadError = UploadError::Api("the local copy differs from aura-api's");

/// The size of the file at `path`.
async fn local_size(path: &Path) -> Result<u64, UploadError> {
    let meta = tokio::fs::metadata(path)
        .await
        .map_err(|e| UploadError::io(path, e))?;
    if !meta.is_file() {
        let not_a_file = std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file");
        return Err(UploadError::io(path, not_a_file));
    }
    Ok(meta.len())
}

fn copied(reference: &AttachmentRef) {
    tracing::debug!(
        upload_id = %reference.upload_id,
        bytes = reference.bytes,
        "Copied an upload to aura-api"
    );
}

/// Log that `reference` stays on this computer only, and why.
fn kept_here(reference: &AttachmentRef, error: &UploadError) {
    tracing::warn!(
        upload_id = %reference.upload_id,
        %error,
        "An upload is kept on this computer only"
    );
}

fn say_not_signed_in() {
    if !SAID_NOT_SIGNED_IN.swap(true, Ordering::Relaxed) {
        tracing::info!("Not signed in to ZID: attachments are kept on this computer only");
    }
}
