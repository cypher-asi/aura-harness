//! What a user's attachments become in the app: staged in the upload
//! store (`<data dir>/uploads`) as the message arrives, so prompts, the
//! queue file and the record carry only [`AttachmentRef`]s; then put in
//! the agent's workspace when its turn starts, the images also given to
//! the model as image input.
//!
//! A file has no size limit (the user's decision; see
//! `aura_core_types::attachments`), so a file is moved by its path, from
//! where the user picked it to the store and from the store to the
//! workspace or the agent's cloud machine, a step at a time. Only an
//! image the model sees is read into memory. A message that carries a
//! file by its path is staged off the event loop ([`staging`]).

use super::agent_events::AgentUi;
use super::subagents::lock;
use super::{AgentHub, LoopState};
use aura_core_types::attachments::{with_attachments_note, AttachmentKind, AttachmentRef};
use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_engine_cloud::hub::TurnUpload;
use aura_exec_tools::uploads::{
    place_file_in_workspace, place_in_workspace, NewAttachment, UploadData, UploadError,
    UploadStore,
};
use aura_model::{ContentBlock, ImageSource};
use aura_ui::events::{Attachment, AttachmentData, AttachmentView, UploadOutcome};
use aura_ui::UiCommand;
use base64::Engine as _;
use std::fmt::Write as _;
use std::path::Path;
use tracing::{info, warn};

/// Folder of the data dir that keeps the app's copy of every upload.
const UPLOADS_FOLDER: &str = "uploads";

/// The app's upload store: kept in the data dir, with its durable copies
/// at aura-api once the app connected it ([`api::connect`]).
pub(crate) fn store(hub: &AgentHub) -> UploadStore {
    #[cfg(test)]
    if let Some(store) = hub.inbox.test_uploads.get() {
        return store.clone();
    }
    store_in(lock(&hub.registry).data_dir()).with_api(hub.inbox.uploads_api.get().cloned())
}

/// The upload store in `data_dir`, on this computer only: for reading
/// what is kept here.
pub(crate) fn store_in(data_dir: &Path) -> UploadStore {
    UploadStore::new(data_dir.join(UPLOADS_FOLDER))
}

/// Stage `attachments` of a message to `agent` in the upload store.
/// Failure leaves the message unsent; the caller explains how to retry.
/// On the event loop this is for attachments held in memory; ones
/// carried by their path are staged off it ([`staging`]).
pub(super) async fn stage(
    state: &LoopState<'_>,
    agent: AgentId,
    attachments: &[Attachment],
) -> Result<Vec<AttachmentRef>, String> {
    if attachments.is_empty() {
        return Ok(Vec::new());
    }
    let ui = AgentUi::new(state.commands.clone(), agent);
    stage_and_tell(&store(&state.hub), &ui, attachments).await
}

/// Stage `attachments` in `store`, tell their chat `ui` how it went and
/// start their durable copies at aura-api.
async fn stage_and_tell(
    store: &UploadStore,
    ui: &AgentUi,
    attachments: &[Attachment],
) -> Result<Vec<AttachmentRef>, String> {
    let staged = stage_in(store, attachments).await;
    for command in staged_commands(store, attachments, &staged) {
        ui.send(command).await;
    }
    if let Ok(refs) = &staged {
        info!(agent = %ui.agent_id(), count = refs.len(), "Staged attachments");
        if let Some(warning) = api::copy(store, refs, attachments, ui).await {
            ui.send(UiCommand::ShowWarning(warning)).await;
        }
    }
    staged
}

/// What the chat is told of `attachments` once staging them in `store`
/// came to `staged`: their chips stop showing them as sending, the
/// stored ones know where the app's copy is, and a failure is also said
/// as a warning.
pub(crate) fn staged_commands(
    store: &UploadStore,
    attachments: &[Attachment],
    staged: &Result<Vec<AttachmentRef>, String>,
) -> Vec<UiCommand> {
    match staged {
        Ok(refs) => vec![UiCommand::Uploads(UploadOutcome::Stored(
            refs.iter()
                .map(|reference| AttachmentView {
                    // Staged names are sanitized, so this stays in the
                    // store; no need to look on disk.
                    local_path: Some(
                        store
                            .root()
                            .join(reference.upload_id.as_str())
                            .join(&reference.name),
                    ),
                    ..AttachmentView::from(reference)
                })
                .collect(),
        ))],
        Err(problem) => vec![UiCommand::Uploads(UploadOutcome::Failed {
            attachments: attachments.iter().map(unsent_without_bytes).collect(),
            reason: problem.clone(),
        })],
    }
}

/// `attachment` as the chat names it, without its bytes, which the chat
/// already has.
fn unsent_without_bytes(attachment: &Attachment) -> AttachmentView {
    AttachmentView {
        preview: None,
        ..AttachmentView::unsent(attachment)
    }
}

/// Stage `attachments` in `store` under one new upload, with a thumbnail
/// beside each image's original.
///
/// # Errors
/// Why they could not be staged, for the user.
pub(crate) async fn stage_in(
    store: &UploadStore,
    attachments: &[Attachment],
) -> Result<Vec<AttachmentRef>, String> {
    let new: Vec<NewAttachment<'_>> = attachments
        .iter()
        .map(|a| NewAttachment {
            name: &a.name,
            media_type: &a.media_type,
            kind: a.kind,
            label: a.label,
            data: match &a.data {
                AttachmentData::Bytes(bytes) => UploadData::Bytes(bytes),
                AttachmentData::File { path, bytes } => UploadData::File {
                    path,
                    bytes: *bytes,
                },
            },
        })
        .collect();
    let refs = store
        .stage_all(now_ms(), &new)
        .await
        .map_err(|e| e.to_string())?;
    // An image is always in memory; a file by its path gets no thumbnail.
    let data: Vec<&[u8]> = (attachments.iter())
        .map(|a| a.data.as_bytes().map_or(&[][..], |bytes| &bytes[..]))
        .collect();
    thumbnail::store_thumbnails(store, &refs, &data).await;
    Ok(refs)
}

/// What a local turn's model gets for its attachments.
#[derive(Debug, Default)]
pub(crate) struct Delivered {
    /// The images, as image blocks, in order
    pub images: Vec<ContentBlock>,
    /// The attachments put in the workspace
    pub placed: Vec<AttachmentRef>,
    /// The ones that weren't, each with why
    pub failed: Vec<(String, String)>,
}

impl Delivered {
    /// `text` with the note on what was attached, and on what couldn't be.
    pub(crate) fn text(&self, text: &str) -> String {
        let mut text = with_attachments_note(text, &self.placed);
        if !self.failed.is_empty() {
            text.push_str("\n\nThe user attached files that could not be delivered:");
            for (name, why) in &self.failed {
                let _ = write!(text, "\n- {name}: {why}");
            }
        }
        text
    }
}

/// Put each of `refs` from `store` in `workspace`, reading the images
/// for the model. A file is copied from the store by its path, whatever
/// its size.
pub(crate) async fn deliver_local(
    store: &UploadStore,
    workspace: &Path,
    refs: &[AttachmentRef],
) -> Delivered {
    let mut delivered = Delivered::default();
    for reference in refs {
        match place(store, workspace, reference).await {
            Ok(image) => {
                if let Some(data) = image {
                    delivered.images.push(image_block(reference, &data));
                }
                delivered.placed.push(reference.clone());
            }
            Err(e) => {
                warn!(name = %reference.name, error = %e, "Could not deliver an attachment");
                delivered
                    .failed
                    .push((reference.name.clone(), e.to_string()));
            }
        }
    }
    delivered
}

/// Put `reference`'s file in `workspace` from `store` (from aura-api
/// when the local copy is gone). Returns its bytes when it is an image
/// the model is shown: the only attachment read into memory.
async fn place(
    store: &UploadStore,
    workspace: &Path,
    reference: &AttachmentRef,
) -> Result<Option<Vec<u8>>, UploadError> {
    if reference.kind == AttachmentKind::Image {
        let data = store.read(reference).await?;
        place_in_workspace(workspace, reference, &data).await?;
        return Ok(Some(data));
    }
    let source = store.ensure_local(reference).await?;
    place_file_in_workspace(workspace, reference, &source).await?;
    Ok(None)
}

/// `refs` as a cloud agent's turn carries them: each with where its file
/// is in `store`, for the hub to send to the node a part at a time; and
/// the ones that aren't there, each with why. Nothing is read here. A
/// local copy that is gone is fetched back from aura-api first, which
/// for a large file takes a while on the loop; that is rare (the store
/// was emptied since the message was sent).
pub(crate) async fn for_node(
    store: &UploadStore,
    refs: &[AttachmentRef],
) -> (Vec<TurnUpload>, Vec<(String, String)>) {
    let mut uploads = Vec::with_capacity(refs.len());
    let mut failed = Vec::new();
    for reference in refs {
        match store.ensure_local(reference).await {
            Ok(path) => uploads.push(TurnUpload {
                reference: reference.clone(),
                path,
            }),
            Err(e) => failed.push((reference.name.clone(), e.to_string())),
        }
    }
    (uploads, failed)
}

/// The model's image block for `data`.
pub(crate) fn image_block(reference: &AttachmentRef, data: &[u8]) -> ContentBlock {
    ContentBlock::Image {
        source: ImageSource {
            source_type: "base64".to_string(),
            media_type: reference.media_type.clone(),
            data: base64::engine::general_purpose::STANDARD.encode(data),
        },
    }
}

mod api;
pub(crate) use api::connect as connect_api;
mod grants;
pub(crate) mod media;
pub(crate) use grants::{authorize_delivery, forwarded};

mod reload;
pub(crate) mod staging;
#[cfg(test)]
mod tests;
mod thumbnail;

pub(crate) use reload::with_local_copies;
