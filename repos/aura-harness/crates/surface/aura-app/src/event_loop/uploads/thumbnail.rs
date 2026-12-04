//! The second version of every image the app stores: a small PNG kept
//! beside the original (`UploadStore::put_thumbnail`), which the chat
//! shows inline and in a rebuilt chat's history. The original stays the
//! full-quality copy, which the image viewer reads.
//!
//! A thumbnail that can't be made (bytes that don't decode, a disk
//! that fails) is logged and skipped: the message goes all the same, and
//! the chat falls back to the original.

use aura_core_types::attachments::{AttachmentKind, AttachmentRef};
use aura_exec_tools::uploads::{UploadStore, IO_TIMEOUT};
use image::{ImageFormat, ImageReader, Limits};
use std::io::Cursor;
use tracing::warn;

/// Longest side of a thumbnail, in pixels: sharp in a chat row on a
/// high-density screen, a small fraction of the original's bytes.
pub(crate) const THUMB_SIDE: u32 = 512;

/// Largest side an image may have to be decoded at all, so a crafted
/// file can't ask for gigabytes.
const MOST_SIDE: u32 = 16_384;

/// Most bytes the decoder may allocate for one image.
const MOST_ALLOC: u64 = 512 * 1024 * 1024;

/// `data` shrunk to fit [`THUMB_SIDE`] a side as PNG, keeping its aspect
/// ratio and transparency; an image already that small is kept at its
/// size, never enlarged. `None` when `data` is not an image that decodes.
pub(crate) fn encode_thumbnail(data: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MOST_SIDE);
    limits.max_image_height = Some(MOST_SIDE);
    limits.max_alloc = Some(MOST_ALLOC);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let small = if image.width() > THUMB_SIDE || image.height() > THUMB_SIDE {
        image.thumbnail(THUMB_SIDE, THUMB_SIDE)
    } else {
        image
    };
    let mut png = Cursor::new(Vec::new());
    small.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// `work` on the blocking pool under the upload store's timeout; `None`
/// when it failed, panicked or took too long.
async fn blocking_timeout<T: Send + 'static>(
    work: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    let task = tokio::task::spawn_blocking(work);
    tokio::time::timeout(IO_TIMEOUT, task).await.ok()?.ok()?
}

/// Make and store a thumbnail for each image of `refs`, whose bytes are
/// `data` in the same order. Failures are logged, never returned.
pub(crate) async fn store_thumbnails(store: &UploadStore, refs: &[AttachmentRef], data: &[&[u8]]) {
    for (reference, bytes) in refs.iter().zip(data) {
        if reference.kind != AttachmentKind::Image {
            continue;
        }
        let bytes = bytes.to_vec();
        let Some(png) = blocking_timeout(move || encode_thumbnail(&bytes)).await else {
            warn!(name = %reference.name, "No thumbnail: the image did not decode in time");
            continue;
        };
        if let Err(error) = store.put_thumbnail(reference, &png).await {
            warn!(name = %reference.name, %error, "Could not store a thumbnail");
        }
    }
}
