//! Connecting the upload store to aura-api: the durable copy of each
//! upload goes there, signed in with the zID session's access token. The
//! app holds no Blob token; aura-api does.

use super::AgentHub;
use aura_auth::AuthManager;
use aura_core_types::attachments::AttachmentRef;
use aura_exec_tools::generation::GenerationApi;
use aura_exec_tools::uploads::{SignIn, UploadApi, UploadStore};
use aura_ui::events::Attachment;
use std::sync::Arc;
use tracing::{debug, info, warn};
use zeroize::Zeroizing;

/// How close to its expiry the access token is renewed before an upload,
/// which may take up to a minute.
const TOKEN_MARGIN_SECS: i64 = 120;

/// The signed-in zID session's access token, asked for at each call and
/// renewed when it is close to expiry.
struct ZidSignIn(Arc<AuthManager>);

#[async_trait::async_trait]
impl SignIn for ZidSignIn {
    async fn bearer(&self) -> Option<Zeroizing<String>> {
        match self.0.zid_access_token(TOKEN_MARGIN_SECS).await {
            Ok(token) => token,
            Err(error) => {
                debug!(%error, "No zID token for aura-api");
                None
            }
        }
    }
}

/// Point `hub`'s uploads at aura-api (`AURA_API_URL`, else
/// `https://api.aura.ai`), signed in as `auth`'s zID session. With an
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
/// zID session, whose token the gateway takes as it does for models.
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
