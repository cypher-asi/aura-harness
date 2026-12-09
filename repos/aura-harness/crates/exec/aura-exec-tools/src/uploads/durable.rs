//! The durable copies of uploads, kept by aura-api: making them, reading
//! them back when the local copy is gone, and checking them before an
//! upload is passed on.

use super::api::Signed;
use super::{AttachmentRef, UploadError, UploadStore};
use std::sync::atomic::{AtomicBool, Ordering};

/// What [`UploadStore::copy_to_api`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiCopy {
    /// aura-api keeps a copy of each.
    Stored,
    /// Nobody is signed in to zOS, so they stay on this computer only.
    NotSignedIn,
    /// The store has no aura-api, so they stay on this computer only.
    NoApi,
}

/// Whether the store said once that, without a sign-in, uploads stay here.
static SAID_NOT_SIGNED_IN: AtomicBool = AtomicBool::new(false);

impl UploadStore {
    /// Copy each of `refs`, with its bytes in `data` (in the same order),
    /// to aura-api, which keeps the durable copy.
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
            tracing::debug!(
                upload_id = %reference.upload_id,
                bytes = reference.bytes,
                "Copied an upload to aura-api"
            );
        }
        Ok(ApiCopy::Stored)
    }

    /// The bytes of `reference`'s file: the local copy, else aura-api's.
    ///
    /// # Errors
    /// [`UploadError::BadName`] for a name that isn't plain,
    /// [`UploadError::TooLarge`] for a file over any limit, the read's
    /// error, or why aura-api's copy couldn't be read.
    pub async fn read(&self, reference: &AttachmentRef) -> Result<Vec<u8>, UploadError> {
        match self.read_local(reference).await {
            Err(err) if err.is_missing() => match &self.api {
                Some(api) => match api.get(reference).await? {
                    Signed::Done(Some(bytes)) => Ok(bytes),
                    Signed::Done(None) => Err(err),
                    Signed::NotSignedIn => Err(UploadError::NotSignedIn),
                },
                None => Err(err),
            },
            other => other,
        }
    }

    /// Before `reference` is passed on: check the local copy matches
    /// aura-api's, and give aura-api one when it has none. A local-only
    /// store just checks the local copy is readable.
    ///
    /// The local copy is what is delivered, so when it is there, aura-api
    /// being unreachable or nobody being signed in is logged and doesn't
    /// stop it; a copy that differs from aura-api's always does.
    ///
    /// # Errors
    /// A local copy that differs from aura-api's or can't be read, or no
    /// copy anywhere.
    pub async fn ensure_durable(&self, reference: &AttachmentRef) -> Result<(), UploadError> {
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
            (Some(local), Ok(Signed::Done(Some(remote)))) if local != remote => {
                Err(UploadError::Api("the local copy differs from aura-api's"))
            }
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
        tracing::info!("Not signed in to zOS: attachments are kept on this computer only");
    }
}
