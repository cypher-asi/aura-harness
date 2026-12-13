//! The user's cloud hub, made by aura-api in Aura's own boxd account
//! (`POST /v1/hub/cloud`): what the coordinator's switch and `aura cloud
//! activate` run.
//!
//! - [`HubSwitch::running`] reads only: the user's running cloud hub as
//!   aura-api's `hubs` row has it.
//! - [`HubSwitch::make`] asks aura-api to make the hub run the given
//!   cloud build (the one this computer's hub gives its machines), or
//!   carry on making it, every [`Poll::every`] until it is ready or
//!   failed, at most [`Poll::limit`] in all, saying each new step and
//!   each new transient reason as a line. A hub on another build is
//!   refreshed onto it, and an asleep one is woken.
//! - [`HubSwitch::sleep`] puts the made hub to sleep.
//!
//! ## Invariants
//!
//! - No boxd key on this computer is used or needed: aura-api makes the
//!   hub with its own key, and the desktop never runs anything on the
//!   hub's machine.
//! - The hub runs the same build as the members: the record they fetch
//!   it by ([`build_source_of`]), never a build of its own.
//! - Every call to aura-api carries a zID token renewed for it, so a
//!   make that runs for minutes still has a sign-in under 10 minutes old.
//! - A refusal, a failed make or the overall limit ends the make; only a
//!   call that didn't reach aura-api is tried again, a few times at most.

mod adopted;
mod fresh;
mod poll;
#[cfg(test)]
pub(crate) mod tests;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

pub use crate::hub_activate::HubRow;
pub use adopted::adopted_build;
pub use aura_hub_client::{CloudBuildSource, CloudHubView};
pub use fresh::AuraApiHubs;
pub use poll::{make_hub, Made, MAX_UNREACHABLE};

/// Why a call to aura-api about the cloud hub failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    /// aura-api refused, or answered something unreadable: asking again
    /// won't help.
    Refused(String),
    /// aura-api couldn't be reached or didn't answer in time.
    Unreachable(String),
}

impl std::fmt::Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(why) | Self::Unreachable(why) => f.write_str(why),
        }
    }
}

/// aura-api's cloud hub routes, as the user calls them.
#[async_trait]
pub trait CloudHubs: Send + Sync {
    /// The user's live hub as aura-api has it (`GET /v1/hub`), if any.
    ///
    /// # Errors
    /// aura-api's answer, as a sentence.
    async fn running(&self) -> Result<Option<HubRow>, String>;

    /// Run aura-api's next steps of making the user's cloud hub run
    /// `build` (`POST /v1/hub/cloud`), and say where it stands.
    ///
    /// # Errors
    /// [`StepError`]: refused, or unreachable.
    async fn make_step(&self, build: &CloudBuildSource) -> Result<CloudHubView, StepError>;

    /// Put the user's made cloud hub to sleep
    /// (`POST /v1/hub/cloud/sleep`), and say where it stands; `None` when
    /// no cloud hub was ever asked for (aura-api's 404).
    ///
    /// # Errors
    /// [`StepError`]: refused, or unreachable.
    async fn sleep(&self) -> Result<Option<CloudHubView>, StepError>;
}

/// The cloud build `cached` names, as aura-api takes it: what a member
/// fetches its build by, so the hub runs the same build.
#[must_use]
pub fn build_source_of(cached: &aura_engine_cloud::build_cache::CachedBuild) -> CloudBuildSource {
    CloudBuildSource {
        build: cached.build.clone(),
        sha256: cached.sha256.clone(),
        commit: cached.commit.clone(),
        holder: cached.runner.clone(),
        capability: cached.capability.clone(),
    }
}

/// How often and how long [`HubSwitch::make`] asks aura-api.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Poll {
    /// The pause between two calls.
    pub every: Duration,
    /// The longest the whole make may take.
    pub limit: Duration,
}

impl Default for Poll {
    fn default() -> Self {
        Self {
            every: Duration::from_secs(3),
            limit: Duration::from_secs(20 * 60),
        }
    }
}

/// The user's cloud hub at aura-api, and how it is polled.
#[derive(Clone)]
pub struct HubSwitch {
    /// aura-api's cloud hub routes.
    pub hubs: Arc<dyn CloudHubs>,
    /// How the make is polled.
    pub poll: Poll,
}

impl std::fmt::Debug for HubSwitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubSwitch")
            .field("poll", &self.poll)
            .finish_non_exhaustive()
    }
}

impl HubSwitch {
    /// The user's cloud hub when one runs.
    ///
    /// # Errors
    /// aura-api's answer, as a sentence, when it can't say.
    pub async fn running(&self) -> Result<Option<HubRow>, String> {
        let row = self.hubs.running().await?;
        Ok(row.filter(HubRow::is_running_cloud_hub))
    }

    /// Make the user's cloud hub run `build` through aura-api, or carry on
    /// making it, telling `on_line` each new step and transient reason.
    ///
    /// # Errors
    /// Why it wasn't made, as a sentence.
    pub async fn make(
        &self,
        build: &CloudBuildSource,
        on_line: &(dyn Fn(String) + Send + Sync),
    ) -> Result<Made, String> {
        make_hub(self.hubs.as_ref(), build, self.poll, on_line).await
    }

    /// Put the user's made cloud hub to sleep: whether it sleeps now (a
    /// hub being made or refreshed is left awake), `None` when the user
    /// has no cloud hub to put to sleep.
    ///
    /// # Errors
    /// aura-api's answer, as a sentence.
    pub async fn sleep(&self) -> Result<Option<bool>, String> {
        self.hubs
            .sleep()
            .await
            .map(|view| view.map(|view| view.asleep))
            .map_err(|err| err.to_string())
    }
}
