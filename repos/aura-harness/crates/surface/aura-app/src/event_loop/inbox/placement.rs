//! Where a new member the coordinator starts runs, when it chose that
//! over its channel's placement (`assign`'s `placement`).
//!
//! # Invariants
//!
//! * A member is never started on a kind of machine that can't be had:
//!   the cloud chosen without a cloud key set up is refused before
//!   anything is registered, with the reason, never quietly run here.
//! * This computer is always there: `local` is never refused.

use super::assignments::{named, AssignArgs};
use super::*;
use aura_store_db::ChannelPlacement;

/// Why the cloud can't be used now, or `None` when it can.
pub(crate) type CloudRefusal = fn() -> Option<String>;

/// The check [`refuse_cloud`] runs, kept on the hub's [`Inbox`] so tests
/// don't depend on the cloud key of the machine they run on.
pub(crate) struct CloudCheck(Mutex<CloudRefusal>);

impl Default for CloudCheck {
    fn default() -> Self {
        Self(Mutex::new(configured_cloud_refusal))
    }
}

impl CloudCheck {
    /// Check the cloud with `check` from now on.
    #[cfg(test)]
    pub(crate) fn set(&self, check: CloudRefusal) {
        *lock(&self.0) = check;
    }

    fn get(&self) -> CloudRefusal {
        *lock(&self.0)
    }
}

/// Why the cloud can't be used here: no boxd key in the environment, the
/// `.env` files or the Integrations panel, the test the cloud's start
/// itself makes. `None` when one is set up. Blocking file IO.
fn configured_cloud_refusal() -> Option<String> {
    if crate::integrations::cloud::cloud_configured() {
        return None;
    }
    let config = match aura_config::CloudConfig::reload() {
        Ok(config) => crate::integrations::cloud::cloud_config(config),
        Err(error) => return Some(format!("the cloud settings can't be read: {error}")),
    };
    (!config.is_configured()).then(|| aura_config::MISSING_CREDENTIAL_NOTICE.to_string())
}

/// Why a new member can't run where `chosen` says, as the coordinator is
/// told; `None` when it can, or nothing was chosen.
pub(super) async fn refuse_placement(
    hub: &AgentHub,
    chosen: Option<ChannelPlacement>,
) -> Option<String> {
    if chosen != Some(ChannelPlacement::Cloud) {
        return None;
    }
    let check = hub.inbox.cloud_check.get();
    let why = match tokio::task::spawn_blocking(check).await {
        Ok(why) => why?,
        Err(error) => format!("the cloud check failed: {error}"),
    };
    Some(format!(
        "assign: can't start a member on a cloud machine: {}",
        why.trim().trim_end_matches('.')
    ))
}

/// Refuse a `placement` given with `to`: a member keeps running where it
/// was started.
pub(super) fn refuse_moving(args: &AssignArgs) -> Result<(), String> {
    if args.placement.is_none() || named(args.to.as_deref()).is_none() {
        return Ok(());
    }
    Err(
        "assign: `placement` only sets where a new member runs; a member keeps running \
         where it was started. Leave `placement` out to give work to the member in `to`, or \
         name a permanent agent in `agent` instead of `to` to start a new one there."
            .to_string(),
    )
}

/// What the coordinator is told of where a new member runs, when it chose
/// that: empty when it didn't.
pub(super) fn placement_note(chosen: Option<ChannelPlacement>) -> &'static str {
    match chosen {
        None => "",
        Some(ChannelPlacement::Cloud) => {
            " It runs on a cloud machine of its own, whatever the channel's default, and stays \
             there for later work."
        }
        Some(ChannelPlacement::Local) => {
            " It runs on this computer, whatever the channel's default, and stays here for \
             later work."
        }
    }
}
