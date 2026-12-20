//! # aura-app
//!
//! Layer: surface
//!
//! The agent session host shared by every interactive surface. It opens
//! the agent registry, record store, model provider and kernel factory
//! for a workspace and runs the event loop between them and a UI:
//!
//! - [`session::start`] serves the ratatui terminal (`aura-cli`) and the
//!   native window (`aura-desktop`) over a pair of UI channels.
//! - [`headless::run`] runs one prompt for `aura -p` and prints the
//!   result.
//!
//! Argument parsing stays in the binaries: they turn their flags into
//! [`session::SessionOptions`] or [`headless::HeadlessOptions`].

#![forbid(unsafe_code)]

/// The agent definitions, moved to `aura-engine-registry`.
pub use aura_engine_registry::definitions as agent_definitions;
/// The agent registry, moved to `aura-engine-registry`.
pub use aura_engine_registry::registry as agent_registry;
/// How many builds started here run at once; the app turns the cap on
/// as it starts (`build_slots::enable_from_env`).
pub use aura_exec_tools::build_slots;

pub mod api_server;
pub mod app_log;
pub mod bench_pack;
pub mod chat_notes;
pub mod cloud;
mod db_shadow;
pub mod db_verify;
pub mod event_loop;
pub mod file_checkpoints;
mod github_broker;
mod harness;
pub mod headless;
pub mod hub_access;
pub mod hub_activate;
pub mod hub_client;
pub mod hub_fence;
pub mod hub_mode;
pub mod hub_renew;
pub mod hub_revoke;
pub mod hub_serve;
pub mod hub_setup;
pub mod hub_switch;
pub mod integrations;
pub mod isolation;
mod local_git;
pub mod local_store;
mod long_run;
pub mod model_selection;
pub mod notes;
pub mod phone_link;
pub mod power;
pub(crate) mod previews;
pub mod priority;
pub mod project_instructions;
pub mod record_loader;
pub mod recorded_runs;
pub mod repo_source;
pub mod session;
pub mod session_checkpoint;
pub mod session_helpers;
pub mod shutdown;
pub mod task_repair;
#[cfg(test)]
mod test_git;
pub mod threads;
mod turn_calls;

pub use long_run::parse_duration;

/// The commit this build was made from: `AURA_GIT_SHA` as `build.rs`
/// stamps it (or the environment set it while building); `None` outside
/// a git checkout.
#[must_use]
pub fn git_sha() -> Option<&'static str> {
    option_env!("AURA_GIT_SHA").filter(|sha| !sha.is_empty())
}
