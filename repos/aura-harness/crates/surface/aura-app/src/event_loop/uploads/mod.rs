//! What a user's attachments become in the app: staged in the upload
//! store (`<data dir>/uploads`) as the message arrives, so prompts, the
//! queue file and the record carry only [`AttachmentRef`]s; then put in
//! the agent's workspace when its turn starts, the images also given to
//! the model as image input.

use super::agent_events::AgentUi;
use super::subagents::lock;
use super::{AgentHub, LoopState};
use aura_auth::AuthManager;
use aura_core_protocol::MessageAttachment;
use aura_core_types::attachments::{with_attachments_note, AttachmentKind, AttachmentRef};
use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_exec_tools::uploads::{
    place_in_workspace, HubUnavailable, HubUploads, NewAttachment, Staged, TokenSource, UploadStore,
};
use aura_model::{ContentBlock, ImageSource};
use aura_ui::events::{Attachment, AttachmentView, UploadOutcome};
use aura_ui::UiCommand;
use base64::Engine as _;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use tracing::{info, warn};

/// Folder of the data dir that keeps the app's copy of every upload.
const UPLOADS_FOLDER: &str = "uploads";

/// The app's upload store: its own copy of every upload, also kept on
/// the hub once the event loop has connected it ([`connect_hub`]).
pub(crate) fn store(hub: &AgentHub) -> UploadStore {
    #[cfg(test)]
    if let Some(store) = hub.inbox.test_uploads.get() {
        return store.clone();
    }
    let store = store_in(lock(&hub.registry).data_dir());
    match hub.inbox.upload_hub.get() {
        Some(uploads) => store.with_hub(uploads.clone()),
        None => store,
    }
}

/// The app's own copies of uploads, in `data_dir`, without the hub: what
/// a chat rebuilt from the record reads its thumbnails from.
pub(crate) fn store_in(data_dir: &Path) -> UploadStore {
    UploadStore::new(data_dir.join(UPLOADS_FOLDER))
}

/// Keep uploads on the hub from now on: the gateway at
/// `AURA_GATEWAY_URL`, which stores them in its private Vercel Blob store
/// with the token only it holds. Requests sign in with the zOS session,
/// else `AURA_GATEWAY_JWT`, as each is made.
pub(crate) fn connect_hub(hub: &AgentHub, auth: &Arc<AuthManager>) {
    let auth = Arc::clone(auth);
    let token: TokenSource = Arc::new(move || sign_in(&auth));
    match HubUploads::new(&aura_config::gateway_env::gateway_url(), token) {
        Ok(uploads) => {
            // Already set when the loop opens again in this process: same hub.
            let _ = hub.inbox.upload_hub.set(uploads);
        }
        Err(e) => warn!(error = %e, "Attachments are kept on this computer only"),
    }
}

/// The sign-in the hub takes: the zOS session's token, else
/// `AURA_GATEWAY_JWT`.
fn sign_in(auth: &AuthManager) -> Option<String> {
    match auth.identity() {
        aura_auth::Identity::Zos(session) => Some(session.access_token),
        aura_auth::Identity::Local => {
            aura_config::gateway_env::gateway_var(&aura_config::gateway_env::GATEWAY_JWT)
        }
    }
}

/// Stage `attachments` of a message to `agent` in the upload store.
/// Failure leaves the message unsent; the caller explains how to retry.
pub(super) async fn stage(
    state: &LoopState<'_>,
    agent: AgentId,
    attachments: &[Attachment],
) -> Result<Vec<AttachmentRef>, String> {
    if attachments.is_empty() {
        return Ok(Vec::new());
    }
    let store = store(&state.hub);
    let staged = stage_in(&store, attachments).await;
    let ui = AgentUi::new(state.commands.clone(), agent);
    for command in staged_commands(&store, attachments, &staged) {
        ui.send(command).await;
    }
    let staged = staged?;
    info!(%agent, count = staged.refs.len(), on_hub = staged.kept_local.is_none(), "Staged attachments");
    Ok(staged.refs)
}

/// What the chat is told of `attachments` once staging them in `store`
/// came to `staged`: their chips stop showing them as sending, the
/// stored ones know where the app's copy is, a failure is said with
/// them, and why the hub couldn't keep them, when it couldn't, is shown
/// as an error.
pub(crate) fn staged_commands(
    store: &UploadStore,
    attachments: &[Attachment],
    staged: &Result<Staged, String>,
) -> Vec<UiCommand> {
    match staged {
        Ok(staged) => {
            let views = staged
                .refs
                .iter()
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
                .collect();
            let mut commands = vec![UiCommand::Uploads(UploadOutcome::Stored(views))];
            if let Some(why) = staged.kept_local {
                commands.push(UiCommand::ShowError(kept_local_error(why)));
            }
            commands
        }
        Err(problem) => vec![UiCommand::Uploads(UploadOutcome::Failed {
            attachments: attachments.iter().map(unsent_without_bytes).collect(),
            reason: problem.clone(),
        })],
    }
}

/// What the user is told when the hub couldn't keep a message's
/// attachments.
pub(crate) fn kept_local_error(why: HubUnavailable) -> String {
    format!(
        "Attachments not stored on the hub: {why}. The message went with them, kept on this computer only."
    )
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
) -> Result<Staged, String> {
    let new: Vec<NewAttachment<'_>> = attachments
        .iter()
        .map(|a| NewAttachment {
            name: &a.name,
            media_type: &a.media_type,
            kind: a.kind,
            label: a.label,
            data: &a.data,
        })
        .collect();
    let staged = store
        .stage(now_ms(), &new)
        .await
        .map_err(|e| e.to_string())?;
    let data: Vec<&[u8]> = attachments.iter().map(|a| &*a.data).collect();
    thumbnail::store_thumbnails(store, &staged.refs, &data).await;
    Ok(staged)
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
/// for the model.
pub(crate) async fn deliver_local(
    store: &UploadStore,
    workspace: &Path,
    refs: &[AttachmentRef],
) -> Delivered {
    let mut delivered = Delivered::default();
    for reference in refs {
        let placed = match store.read(reference).await {
            Ok(data) => place_in_workspace(workspace, reference, &data)
                .await
                .map(|_| data),
            Err(e) => Err(e),
        };
        match placed {
            Ok(data) => {
                if reference.kind == AttachmentKind::Image {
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

/// `refs` read from `store` as a cloud agent's node takes them, and the
/// ones that couldn't be read, each with why.
pub(crate) async fn for_node(
    store: &UploadStore,
    refs: &[AttachmentRef],
) -> (Vec<MessageAttachment>, Vec<(String, String)>) {
    let mut wire = Vec::with_capacity(refs.len());
    let mut failed = Vec::new();
    for reference in refs {
        match store.read(reference).await {
            Ok(data) => wire.push(wire_attachment(reference, &data)),
            Err(e) => failed.push((reference.name.clone(), e.to_string())),
        }
    }
    (wire, failed)
}

/// `reference` with its `data`, as a node takes it.
pub(crate) fn wire_attachment(reference: &AttachmentRef, data: &[u8]) -> MessageAttachment {
    MessageAttachment {
        type_: reference.kind.word().to_string(),
        media_type: reference.media_type.clone(),
        data: base64::engine::general_purpose::STANDARD.encode(data),
        name: Some(reference.name.clone()),
        source_url: None,
        upload_id: Some(reference.upload_id.to_string()),
        label: u32::try_from(reference.label).ok().filter(|l| *l > 0),
    }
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

mod grants;
pub(crate) use grants::{authorize_delivery, forwarded};

#[cfg(test)]
mod hub_tests;
mod reload;
#[cfg(test)]
mod tests;
mod thumbnail;

pub(crate) use reload::with_local_copies;
