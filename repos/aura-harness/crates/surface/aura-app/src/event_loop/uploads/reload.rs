//! A chat rebuilt from the record, with what the app still has of its
//! attachments: where its copy is, and the newest images' thumbnails.
//!
//! An image's thumbnail is read when one was stored beside it; an image
//! stored before thumbnails were falls back to its original, within
//! [`MAX_PREVIEWS`]. `local_path` is always the original, which the image
//! viewer reads at full quality.

use aura_core_types::attachments::{
    is_sanitized, AttachmentKind, AttachmentRef, UploadId, MAX_IMAGE_BYTES, UPLOADS_DIR,
};
use aura_exec_tools::uploads::UploadStore;
use aura_ui::events::{AttachmentView, MessageData};
use std::path::Path;
use std::sync::Arc;

/// Most images given their whole original as a thumbnail in one rebuilt
/// chat, the newest first. Stored thumbnails don't count: they are small.
pub(crate) const MAX_PREVIEWS: usize = 8;

/// Most bytes of thumbnails read for one rebuilt chat.
pub(crate) const MAX_PREVIEW_BYTES: u64 = 16 * 1024 * 1024;

/// What is left to read for one rebuilt chat's thumbnails.
struct Budget {
    originals: usize,
    bytes: u64,
}

/// `chat` with each attachment's copy in `store` found, and the newest
/// images' thumbnails read within [`MAX_PREVIEWS`] and
/// [`MAX_PREVIEW_BYTES`]. Reads files: call it off the async threads.
pub(crate) fn with_local_copies(
    store: &UploadStore,
    mut chat: Vec<MessageData>,
) -> Vec<MessageData> {
    let mut budget = Budget {
        originals: MAX_PREVIEWS,
        bytes: MAX_PREVIEW_BYTES,
    };
    for message in chat.iter_mut().rev() {
        for view in message.attachments.iter_mut().rev() {
            let Some(reference) = reference_of(view) else {
                continue;
            };
            let Some(path) = store.local_path(&reference) else {
                continue;
            };
            if view.kind == AttachmentKind::Image {
                let thumbnail = store.local_thumbnail(&reference);
                view.preview = preview_of(thumbnail.as_deref(), &path, view.bytes, &mut budget);
            }
            view.local_path = Some(path);
        }
    }
    chat
}

/// The bytes an image shows inline: its stored `thumbnail`, else its
/// `original` of `bytes` while the budget has room for whole originals.
fn preview_of(
    thumbnail: Option<&Path>,
    original: &Path,
    bytes: u64,
    budget: &mut Budget,
) -> Option<Arc<[u8]>> {
    let data = match thumbnail {
        Some(thumbnail) => read_within(thumbnail, budget.bytes)?,
        None if budget.originals > 0 && bytes <= MAX_IMAGE_BYTES.min(budget.bytes) => {
            let data = read_within(original, budget.bytes)?;
            budget.originals -= 1;
            data
        }
        None => return None,
    };
    budget.bytes = budget.bytes.saturating_sub(data.len() as u64);
    Some(Arc::from(data))
}

/// The bytes of `path` when there are no more than `most`.
fn read_within(path: &Path, most: u64) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > most {
        return None;
    }
    std::fs::read(path).ok()
}

/// The reference `view` was made from, read back from its workspace
/// path; `None` when the path isn't one an upload has.
fn reference_of(view: &AttachmentView) -> Option<AttachmentRef> {
    let rest = view
        .workspace_path
        .strip_prefix(UPLOADS_DIR)?
        .strip_prefix('/')?;
    let (id, name) = rest.split_once('/')?;
    if !is_sanitized(name) {
        return None;
    }
    Some(AttachmentRef {
        upload_id: UploadId::parse(id).ok()?,
        name: name.to_string(),
        media_type: view.media_type.clone(),
        kind: view.kind,
        bytes: view.bytes,
        label: view.label,
    })
}
