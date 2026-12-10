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
    auth: Arc<aura_auth::AuthManager>,
    /// The session's runtime; `None` outside one, and then no token
    runtime: Option<tokio::runtime::Handle>,
}

/// How long the token handed to a pass has left at least: a pass takes
/// seconds, so a minute is room to spare.
const TOKEN_MARGIN_SECS: i64 = 60;

impl NotesSignIn for AuraSignIn {
    fn access_token(&self) -> Option<String> {
        // Called on the sync worker's plain thread, never on a runtime
        // thread (where `block_on` would panic), so it may wait on the
        // session's runtime while zauth renews the token.
        let runtime = self.runtime.as_ref()?;
        runtime
            .block_on(self.auth.zid_access_token(TOKEN_MARGIN_SECS))
            .ok()
            .flatten()
            .map(|token| token.to_string())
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
