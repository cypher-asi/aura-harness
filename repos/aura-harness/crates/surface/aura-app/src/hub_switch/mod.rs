//! The coordinator's switch flipped to the cloud makes the user's cloud
//! hub when they have none (`docs/aura-in-the-cloud.md` P6a, "The
//! switch"): the same steps and guarantees as `aura cloud activate`
//! ([`crate::hub_activate`]), asked and shown in the app.
//!
//! Two calls, one per flip:
//!
//! 1. [`HubSwitch::check`] reads only: the user's hub as aura-api has it,
//!    and when none runs, the review's survey of who else reaches their
//!    machines, for the app to show as an offer.
//! 2. [`HubSwitch::make`], once the user flipped again, runs the
//!    activation with [`ShownConfirm`]: what the review names must be
//!    what the user was shown, or the run stops before anything is made.
//!
//! ## Invariants
//!
//! - Nothing is made, minted or granted before the user confirmed an
//!   offer: `check` only reads, and `make` stops at the review on
//!   anything the offer didn't name.
//! - The device's own boxd key mints the hub's key and never goes to the
//!   hub's machine; the hub holds its own `org`-kind key and a grant for
//!   its own key, no service key and no zID session
//!   (`docs/cloud-isolation.md` D1, D3, D4, I1 to I9 unchanged).
//! - A hub that already runs is left as it is: neither call touches its
//!   machine.

mod confirm;
mod fresh;
#[cfg(test)]
pub(crate) mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use aura_engine_cloud::hub_host::activate::{survey, Activated, Exposure, HubGrants, HubKey};

use crate::hub_activate::{
    hub_plan, prepare, run_on, saved_install, ActivateError, ActivationStep, Asking, DeviceBoxd,
    HubAccount, HubRow,
};

pub use confirm::{ShownConfirm, NEW_SINCE_SHOWN};
pub use fresh::FreshDevice;

/// What the user is told a cloud hub costs.
pub const HUB_COST: &str = "about €30 to €60 a month";

/// The machine named while this install has no id yet.
const UNNAMED_HUB: &str = "your cloud hub's machine";

/// Where the user's cloud hub stands, as the first flip finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubCheck {
    /// It runs: the coordinator moves at once.
    Running(HubRow),
    /// None runs: the user is offered one, naming what the review found.
    Offer(Exposure),
}

/// What [`HubSwitch::make`] came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Made {
    /// A hub was running already; nothing was touched.
    Running(HubRow),
    /// The activation ran to its end.
    Activated(Activated),
}

/// Everything the switch reaches: the user's account at aura-api, the
/// device's boxd, and the cloud folder with this install's id and build.
#[derive(Clone)]
pub struct HubSwitch {
    /// The user's hub, as aura-api has it.
    pub account: Arc<dyn HubAccount>,
    /// aura-api's hub routes, with the user's own sign-in.
    pub grants: Arc<dyn HubGrants>,
    /// The device's own boxd.
    pub device: DeviceBoxd,
    /// `AURA_HOME/cloud`.
    pub cloud_home: PathBuf,
}

impl std::fmt::Debug for HubSwitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubSwitch")
            .field("device", &self.device)
            .field("cloud_home", &self.cloud_home)
            .finish_non_exhaustive()
    }
}

impl HubSwitch {
    /// The user's cloud hub when one runs.
    ///
    /// # Errors
    /// [`ActivateError::Account`] when aura-api can't say.
    pub async fn running(&self) -> Result<Option<HubRow>, ActivateError> {
        let row = self
            .account
            .current_hub()
            .await
            .map_err(ActivateError::Account)?;
        Ok(row.filter(HubRow::is_running_cloud_hub))
    }

    /// The review's survey, read with the device's own key: who else
    /// reaches the user's machines. Reads only.
    ///
    /// # Errors
    /// [`ActivateError::Step`] when boxd can't answer.
    pub async fn survey(&self) -> Result<Exposure, ActivateError> {
        let machine = saved_install(&self.cloud_home).map_or_else(
            || UNNAMED_HUB.to_string(),
            |install| hub_plan(&install).machine,
        );
        Ok(survey(
            self.device.vms.as_ref(),
            self.device.roster.as_ref(),
            &machine,
        )
        .await?)
    }

    /// The first flip: a running hub, else the offer to make one.
    ///
    /// # Errors
    /// As [`Self::running`] and [`Self::survey`].
    pub async fn check(&self) -> Result<HubCheck, ActivateError> {
        if let Some(row) = self.running().await? {
            return Ok(HubCheck::Running(row));
        }
        Ok(HubCheck::Offer(self.survey().await?))
    }

    /// The flip that confirmed the offer `shown`: make, or finish, the
    /// user's cloud hub, its key minted with the device's own key, telling
    /// `on_step` each step. A hub running by now is left alone.
    ///
    /// # Errors
    /// What was missing, or the step that stopped and why; a review that
    /// names more than `shown` stops before anything is made.
    pub async fn make(
        &self,
        shown: &Exposure,
        on_step: &(dyn Fn(ActivationStep) + Send + Sync),
    ) -> Result<Made, ActivateError> {
        if let Some(row) = self.running().await? {
            return Ok(Made::Running(row));
        }
        let prepared = prepare(&self.cloud_home)?;
        let key = HubKey::Mint {
            keys: self.device.keys.as_ref(),
            org: self.device.org.clone(),
        };
        let confirm = ShownConfirm::new(shown.clone());
        let asking = Asking {
            confirm: &confirm,
            on_step,
        };
        let done = run_on(&self.device, prepared, key, self.grants.as_ref(), asking).await?;
        Ok(Made::Activated(done))
    }
}

/// The offer the first flip shows in the coordinator's chat.
#[must_use]
pub fn offer_text(exposure: &Exposure) -> String {
    let found = if exposure.is_empty() {
        "Nobody else in your boxd org reaches your machines, and every machine of yours there \
         is isolated."
            .to_string()
    } else {
        exposure.describe()
    };
    format!(
        "You have no cloud hub yet, so this coordinator stays here for now. Moving it to the \
         cloud also makes your cloud hub: one private, isolated machine in your boxd org \
         (aura-hub, always on, {HUB_COST}). It gets a boxd key of its own that can't reach that \
         machine, and a grant made with your zID sign-in; it holds no service key.\n\n{found}\n\n\
         Flip the switch to the cloud again within 10 minutes to make it and move this \
         coordinator. Anything else makes nothing."
    )
}

/// What to say once [`HubSwitch::make`] ran.
#[must_use]
pub fn made_text(made: &Made) -> String {
    match made {
        Made::Running(row) => format!(
            "Your cloud hub was already running on {}; nothing was changed.",
            row.machine.as_deref().unwrap_or("its machine")
        ),
        Made::Activated(done) => crate::hub_activate::describe(done),
    }
}
