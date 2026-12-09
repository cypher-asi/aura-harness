//! Connecting the upload store to aura-api: the durable copy of each
//! upload goes there, signed in with the zOS session's access token. The
//! app holds no Blob token; aura-api does.

use super::AgentHub;
use aura_auth::{AuthManager, Identity};
use aura_core_types::attachments::AttachmentRef;
use aura_exec_tools::uploads::{SignIn, UploadApi, UploadStore};
use aura_ui::events::Attachment;
use std::sync::Arc;
use tracing::{info, warn};
use zeroize::Zeroizing;

/// The signed-in zOS session's access token, read at each call so a
/// renewed one is used as soon as it is saved.
struct ZosSignIn(Arc<AuthManager>);

impl SignIn for ZosSignIn {
    fn bearer(&self) -> Option<Zeroizing<String>> {
        match self.0.identity() {
            Identity::Zos(session) => Some(Zeroizing::new(session.access_token)),
            Identity::Local => None,
        }
    }
}

/// Point `hub`'s uploads at aura-api (`AURA_API_URL`), signed in as
/// `auth`'s zOS session. Without `AURA_API_URL`, or with one that isn't
/// an origin, that is logged and uploads stay on this computer.
pub(crate) fn connect(hub: &AgentHub, auth: Arc<AuthManager>) {
    let Some(origin) = aura_config::aura_api_env::aura_api_url() else {
        info!("AURA_API_URL is not set: attachments are kept on this computer only");
        return;
    };
    match UploadApi::new(&origin, Arc::new(ZosSignIn(auth))) {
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

/// Copy the staged `refs` of `attachments` to aura-api. What the chat
/// shows when that failed: the message still goes, from the local copy.
pub(super) async fn copy(
    store: &UploadStore,
    refs: &[AttachmentRef],
    attachments: &[Attachment],
) -> Option<String> {
    let data: Vec<&[u8]> = attachments.iter().map(|a| &*a.data).collect();
    store
        .copy_to_api(refs, &data)
        .await
        .err()
        .map(|error| format!("Attachments kept on this computer only: {error}"))
}
