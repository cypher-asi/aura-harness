//! [`NotesSignIn`]: where Notes sync gets the bearer it calls aura-api
//! with.
//!
//! The sync worker asks before every pass, on its own thread, so it always
//! sends a fresh token: zID access tokens last minutes and are renewed by
//! the session that holds them. The token is never logged or kept past
//! the pass.

use std::sync::Arc;

/// Hands out the signed-in user's bearer for aura-api.
pub trait NotesSignIn: Send + Sync {
    /// A fresh access token, `None` while signed out. Called from a plain
    /// thread, never from inside an async runtime.
    fn access_token(&self) -> Option<String>;
}

/// The session's sign-in: the zID session the vault holds.
struct AuraSignIn {
    #[allow(dead_code)] // read once the zID session lands (below)
    auth: Arc<aura_auth::AuthManager>,
    /// The session's runtime; `None` outside one, and then no token
    #[allow(dead_code)]
    runtime: Option<tokio::runtime::Handle>,
}

impl NotesSignIn for AuraSignIn {
    fn access_token(&self) -> Option<String> {
        // The zID session (`AuthManager::zid_access_token`, RUS822's
        // sign-in change) is aura-api's only bearer. Until it is on this
        // branch there is none to hand out, so sync shows "sign in to sync"
        // and sends nothing. Once it is:
        // `self.runtime?.block_on(self.auth.zid_access_token(60))`, its
        // token as text, `None` on an error.
        None
    }
}

/// The sign-in of the session holding `auth`. Called from inside the
/// session's runtime, whose handle the worker borrows to renew tokens.
#[must_use]
pub(crate) fn sign_in(auth: &Arc<aura_auth::AuthManager>) -> Arc<dyn NotesSignIn> {
    Arc::new(AuraSignIn {
        auth: Arc::clone(auth),
        runtime: tokio::runtime::Handle::try_current().ok(),
    })
}
