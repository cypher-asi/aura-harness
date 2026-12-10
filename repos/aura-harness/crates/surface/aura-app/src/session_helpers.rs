//! Thin re-export layer over [`aura_agent::session_bootstrap`].
//!
//! Phase 3 consolidated every non-TUI-specific helper into the library
//! crate so `aura-node`, the TUI harness, and any future embedder read
//! the same env-var / policy / executor wiring. This file used to own
//! ~125 lines of that code; it now just re-exports the canonical
//! versions. New helpers should land in
//! [`aura_agent::session_bootstrap`] directly rather than here.
//!
//! Phase 9 surface-layer narrowing: credential storage lives in
//! [`aura_auth::Vault`] (surface) only. The agent-layer
//! `load_auth_token` returns the env-var only; surface-layer
//! composition (here) falls back to the stored zID session's access
//! token, so `aura login` feeds the agent loop. The event loop keeps it
//! renewed from then on (`event_loop::auth::sync_router_token`).

pub use aura_agent::session_bootstrap::{
    build_executor_router_with_config, default_agent_config_with_auth, open_store,
    resolve_store_path,
};

/// Phase 9 surface-layer wrapper around
/// [`aura_agent::session_bootstrap::default_agent_config_with_auth`].
///
/// Composes the env-var lookup (from `aura-agent`) with the
/// credential-store lookup (from `aura-auth`) before handing the
/// resolved `Option<String>` to the agent-layer helper. The
/// previous `default_agent_config(model)` shape is preserved as a
/// pass-through so existing callers see no behaviour change.
#[must_use]
pub fn default_agent_config(model: impl Into<String>) -> aura_agent::AgentLoopConfig {
    let auth_token = aura_agent::session_bootstrap::load_auth_token()
        .or_else(stored_zid_token);
    default_agent_config_with_auth(model, auth_token)
}

/// The stored zID session's access token, as it was last renewed.
fn stored_zid_token() -> Option<String> {
    aura_auth::Vault::default_location()
        .ok()?
        .zid_session()
        .map(|session| session.access_token)
}
