//! Connecting the upload store to aura-api: the durable copy of each
//! upload goes there, signed in with the ZID session's access token. The
//! app holds no Blob token; aura-api does.

use super::{AgentHub, AgentUi};
use aura_auth::AuthManager;
use aura_core_types::attachments::AttachmentRef;
use aura_exec_tools::generation::GenerationApi;
use aura_exec_tools::uploads::{SignIn, UploadApi, UploadError, UploadStore, PART_BYTES};
use aura_ui::events::Attachment;
use aura_ui::UiCommand;
use std::sync::Arc;
use tracing::{debug, info, warn};
use zeroize::Zeroizing;

/// How close to its expiry the access token is renewed before an upload,
/// which may take up to a minute.
const TOKEN_MARGIN_SECS: i64 = 120;

/// The signed-in ZID session's access token, asked for at each call and
/// renewed when it is close to expiry.
struct ZidSignIn(Arc<AuthManager>);

#[async_trait::async_trait]
impl SignIn for ZidSignIn {
    async fn bearer(&self) -> Option<Zeroizing<String>> {
        match self.0.zid_access_token(TOKEN_MARGIN_SECS).await {
            Ok(token) => token,
            Err(error) => {
                debug!(%error, "No ZID token for aura-api");
                None
            }
        }
    }
}

/// Point `hub`'s uploads at aura-api (`AURA_API_URL`, else
/// `https://api.aura.ai`), signed in as `auth`'s ZID session. With an
/// `AURA_API_URL` that isn't an origin, that is logged and uploads stay
/// on this computer.
pub(crate) fn connect(hub: &AgentHub, auth: Arc<AuthManager>) {
    connect_generation(hub, Arc::clone(&auth));
    let origin = aura_config::aura_api_env::aura_api_origin();
    match UploadApi::new(&origin, Arc::new(ZidSignIn(auth))) {
        Ok(api) => {
            info!(
                origin = api.origin(),
                "Uploads keep their durable copy at aura-api"
            );
            // Set once per app; a second connect keeps the first.
            let _ = hub.inbox.uploads_api.set(api);
        }
        Err(error) => warn!(%error, "Attachments are kept on this computer only"),
    }
}

/// Point `hub`'s generate tools at aura-gateway, signed in as `auth`'s
/// ZID session, whose token the gateway takes as it does for models.
fn connect_generation(hub: &AgentHub, auth: Arc<AuthManager>) {
    let origin = aura_config::gateway_env::gateway_url();
    match GenerationApi::new(&origin, Arc::new(ZidSignIn(auth))) {
        Ok(api) => {
            // Set once per app; a second connect keeps the first.
            let _ = hub.inbox.generation_api.set(api);
        }
        Err(error) => warn!(%error, "Media generation is not available"),
    }
}

/// Copy the staged `refs` of `attachments` to aura-api. What the chat
/// shows when that failed: the message still goes, from the local copy.
///
/// Attachments held in memory are copied before this returns, as they
/// always were. A file carried by its path can be of any size, so its
/// copy goes on a task of its own, read from the store part by part, and
/// says in the chat `ui` if it failed.
pub(super) async fn copy(
    store: &UploadStore,
    refs: &[AttachmentRef],
    attachments: &[Attachment],
    ui: &AgentUi,
) -> Option<String> {
    let mut held = Vec::new();
    let mut data: Vec<&[u8]> = Vec::new();
    let mut files = Vec::new();
    for (reference, attachment) in refs.iter().zip(attachments) {
        match attachment.data.as_bytes() {
            // What fits one request; more (a large pasted image) goes
            // from the store in parts, as a file does.
            Some(bytes) if bytes.len() as u64 <= PART_BYTES => {
                held.push(reference.clone());
                data.push(bytes);
            }
            _ => files.push(reference.clone()),
        }
    }
    copy_files_later(store, files, ui);
    store
        .copy_to_api(&held, &data)
        .await
        .err()
        .map(|error| kept_here(&error))
}

/// What the chat says when a durable copy failed with `error`.
fn kept_here(error: &UploadError) -> String {
    format!("Attachments kept on this computer only: {error}")
}

/// Copy each of `files` from `store` to aura-api on a task of its own.
fn copy_files_later(store: &UploadStore, files: Vec<AttachmentRef>, ui: &AgentUi) {
    if files.is_empty() || store.api().is_none() {
        return;
    }
    let (store, ui) = (store.clone(), ui.clone());
    tokio::spawn(async move {
        for reference in files {
            let Err(error) = store.copy_file_to_api(&reference).await else {
                continue;
            };
            if lacks_parts(&error) {
                // An aura-api from before files in parts: nothing the
                // user can do, and the message went from the local copy.
                info!(name = %reference.name, %error, "aura-api takes no files in parts yet; kept on this computer");
            } else {
                warn!(name = %reference.name, %error, "A file's durable copy failed");
                ui.send(UiCommand::ShowWarning(kept_here(&error))).await;
            }
            return;
        }
    });
}

/// Whether `error` is aura-api not having the routes that take a file
/// in parts.
fn lacks_parts(error: &UploadError) -> bool {
    matches!(
        error,
        UploadError::ApiRejected {
            status: 404 | 405,
            ..
        }
    )
}
