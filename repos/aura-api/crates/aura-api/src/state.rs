//! [`AppState`]: what every request handler shares.

use crate::accounts::Accounts;
use crate::auth::Authenticator;
use axum::extract::FromRef;
use std::sync::Arc;

/// The shared parts of the service, cheap to clone per request.
#[derive(Clone)]
pub struct AppState {
    /// Checks callers' sign-ins.
    pub authenticator: Arc<Authenticator>,
    /// The database requests.
    pub accounts: Arc<dyn Accounts>,
}

impl FromRef<AppState> for Arc<Authenticator> {
    fn from_ref(state: &AppState) -> Self {
        Arc::clone(&state.authenticator)
    }
}
