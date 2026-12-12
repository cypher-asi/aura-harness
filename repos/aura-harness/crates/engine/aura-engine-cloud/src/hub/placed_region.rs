//! Looking a placed agent's machine up in the region it lives in.
//!
//! boxd's regions keep their own machines, and its client sends a call
//! about a machine it hasn't seen to the region new machines are made in
//! (`BOXD_REGION`). A restarted hub has seen none, so a machine made
//! before that setting changed would be asked for in the wrong region,
//! answer not found and wrongly bring its agent back here. Each
//! placement therefore keeps its machine's region
//! ([`PlacedAgent::region`]), and the hub tells the client where the
//! machine lives before it asks for it.
//!
//! A placement from before regions were kept has none. Not found where
//! machines are made now, its machine is also asked for in the home
//! region (where every machine was made before a region was set) before
//! it counts as gone. Found, its region is recorded.

use aura_core_protocol::cloud::{GitClaim, PlanTemplate};

use super::{CloudHub, PlacedAgent};
use crate::fleet::MachineView;
use crate::CloudResult;

impl CloudHub {
    /// Take `hex`'s machine back from boxd, asked for where it lives.
    /// `Ok(None)` only when boxd answered that it is gone there (and, for
    /// a placement without a region, in the home region too).
    pub(super) async fn adopt_where_placed(
        &self,
        hex: &str,
        agent: &PlacedAgent,
        templates: Vec<PlanTemplate>,
        git: Option<GitClaim>,
    ) -> CloudResult<Option<MachineView>> {
        let provider = self.fleet.provider();
        if let Some(region) = &agent.region {
            provider.locate(&agent.machine, region);
        }
        let owner = crate::names::owner_tag(&agent.owner());
        let adopt = |templates, git| {
            self.fleet.adopt_if_present(
                hex,
                &agent.zns,
                &agent.project,
                &agent.machine,
                &owner,
                templates,
                git,
            )
        };
        let found = adopt(templates.clone(), git.clone()).await?;
        if found.is_some() || !self.may_live_at_home(agent) {
            return Ok(found);
        }
        provider.locate(&agent.machine, "");
        adopt(templates, git).await
    }

    /// Whether `agent`'s machine may live in the home region though it
    /// was not found where machines are made now: its placement keeps no
    /// region, and the cloud settings name one other than the home one.
    fn may_live_at_home(&self, agent: &PlacedAgent) -> bool {
        agent.region.is_none() && self.config.region.as_deref().is_some_and(|r| !r.is_empty())
    }

    /// Keep the region `view`'s machine lives in with `hex`'s placement,
    /// for the next restart.
    pub(super) fn record_region(&self, hex: &str, view: &MachineView) {
        let region = &view.machine.region;
        {
            let mut placements = self.placements.lock();
            let Some(placed) = placements.agents.get_mut(hex) else {
                return;
            };
            if placed.region.as_ref() == Some(region) {
                return;
            }
            placed.region = Some(region.clone());
        }
        self.save_placements();
    }
}
