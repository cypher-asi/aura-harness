//! A chat rebuilt from the record, with what the app still has of its
//! attachments: where its copy is, and the newest images' bytes for
//! their thumbnails.

use aura_core_types::attachments::{
    is_sanitized, AttachmentKind, AttachmentRef, UploadId, MAX_IMAGE_BYTES, UPLOADS_DIR,
};
use aura_exec_tools::uploads::UploadStore;
use aura_ui::events::{AttachmentView, MessageData};
use std::sync::Arc;

/// Most images given thumbnails in one rebuilt chat, the newest first.
pub(crate) const MAX_PREVIEWS: usize = 8;

/// Most bytes of thumbnails read for one rebuilt chat.
pub(crate) const MAX_PREVIEW_BYTES: u64 = 16 * 1024 * 1024;

/// `chat` with each attachment's copy in `store` found, and the newest
/// images read for their thumbnails within [`MAX_PREVIEWS`] and
/// [`MAX_PREVIEW_BYTES`]. Reads files: call it off the async threads.
pub(crate) fn with_local_copies(
    store: &UploadStore,
    mut chat: Vec<MessageData>,
) -> Vec<MessageData> {
    let mut previews = 0;
    let mut budget = MAX_PREVIEW_BYTES;
    for message in chat.iter_mut().rev() {
        for view in message.attachments.iter_mut().rev() {
            let Some(path) = reference_of(view).and_then(|r| store.local_path(&r)) else {
                continue;
            };
            let wanted = view.kind == AttachmentKind::Image
                && previews < MAX_PREVIEWS
                && view.bytes <= MAX_IMAGE_BYTES.min(budget);
            if wanted {
                if let Ok(data) = std::fs::read(&path) {
                    budget = budget.saturating_sub(data.len() as u64);
                    previews += 1;
                    view.preview = Some(Arc::from(data));
                }
            }
            view.local_path = Some(path);
        }
    }
    chat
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
