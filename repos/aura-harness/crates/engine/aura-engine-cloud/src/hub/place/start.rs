//! Only a freshly published claim can cancel managed placement. Never adopt,
//! wake or recall a namesake during cancellation: no first turn has run yet.
use super::*;
use crate::provider::MachineInfo;
use aura_core_types::AgentId;
use std::sync::OnceLock;

/// One member start's publication, shared with its cancellation token.
#[derive(Clone, Default)]
pub struct StartClaim(Arc<OnceLock<MachineInfo>>);

impl CloudHub {
    /// Move `request.agent`'s single writer to a cloud machine, showing
    /// each step on `boot`. The caller must hold the agent idle until
    /// this returns.
    ///
    /// # Errors
    ///
    /// When the snapshot, the machine or the record import fails; the
    /// agent then stays here and any machine made for it is destroyed.
    pub async fn place(
        self: &Arc<Self>,
        request: PlaceRequest,
        boot: &BootReporter,
    ) -> CloudResult<MachineView> {
        self.place_start(request, boot, &StartClaim::default())
            .await
    }

    /// Like [`Self::place`], retaining the allocation even if dropped during seeding.
    /// Use a fresh claim for each start.
    ///
    /// # Errors
    /// As for [`Self::place`].
    pub async fn place_start(
        self: &Arc<Self>,
        request: PlaceRequest,
        boot: &BootReporter,
        claim: &StartClaim,
    ) -> CloudResult<MachineView> {
        let _transfer = self.begin_transfer(request.agent)?;
        let hex = request.agent.to_hex();
        boot.fact("agent", request.name.clone());
        if self.is_placed(request.agent) {
            boot.plan(&[BootStage::Connect]);
            return boot
                .run(BootStage::Connect, self.ensure_adopted(&hex, boot))
                .await;
        }
        self.check_placement_reported(&request, &hex, boot).await?;
        let owner_tag = names::owner_tag(&request.owner);
        let relay = self.relay_origin(&request.project_dir).await;
        let prepared = self.prepare(&request, &hex, &owner_tag, boot).await?;
        // The user may have switched accounts while Git prepared the bundle.
        if let Some(provider) = &self.managed {
            provider.check_placement_owner(&request.owner)?;
        }
        let view = self
            .provision_start(prepared.provision.clone(), boot, claim)
            .await?;
        report_env(&view, boot);
        warn_if_not_chosen(&view, prepared.version);
        let seed = self.seed_start(&request, &view, &prepared, boot).await;
        if let Err(err) = seed {
            tracing::warn!(agent = %hex, error = %err, "could not move the agent to its machine; destroying it");
            self.rollback_start(&view, "placement failed").await;
            return Err(err);
        }
        // A rename refreshed while this machine was made missed it: the
        // refresh only reaches placements it saw. Catch it up under the
        // refresh's lock, and register it there, so none is missed.
        let _refresh = self.repository_refresh.lock().await;
        if let Err(err) = self.catch_up_rename(&view, &prepared.github).await {
            self.rollback_start(&view, "placement failed").await;
            return Err(err);
        }
        let placed = placed_agent(
            &request,
            &view,
            prepared.branch.clone(),
            relay.or(prepared.github.repo),
        );
        if let Err(err) = self.commit_placement(&hex, &placed, &view, owner_tag) {
            self.rollback_start(&view, "placement commit failed").await;
            return Err(err);
        }
        Ok(self.fleet.view(&hex).unwrap_or(view))
    }

    async fn check_placement_reported(
        &self,
        request: &PlaceRequest,
        hex: &str,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let stages = PLACE_STAGES.map(|stage| match stage {
            BootStage::Claim if self.managed_fleet() => BootStage::Readiness,
            other => other,
        });
        boot.plan(&stages);
        let stage = BootStage::CheckPlacement;
        let check = boot.wait(
            stage,
            "Checking the cloud account for an existing machine",
            None,
            self.check_new_placement(request, hex),
        );
        boot.run(stage, check).await
    }

    // Only the hub keeps this name. A managed workspace still receives
    // neither a remote nor credentials. Never take the name from a push.
    async fn relay_origin(&self, project: &std::path::Path) -> Option<RepoRef> {
        if !self.grant_backed() {
            return None;
        }
        let slug = aura_exec_merge_queue::forge::origin_slug(project).await?;
        RepoRef::from_full_name(&slug.to_string())
    }

    async fn seed_start(
        &self,
        request: &PlaceRequest,
        view: &MachineView,
        prepared: &Prepared,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let remote_url = prepared.github.canonical.as_ref().map(RepoRef::https_url);
        if let Some(bundle) = prepared.bundle.clone() {
            return self
                .seed_managed(request, view, bundle, &prepared.branch, boot)
                .await;
        }
        self.seed(
            request,
            view,
            prepared.base_commit.as_deref(),
            &prepared.branch,
            remote_url.as_deref(),
            boot,
        )
        .await
    }

    async fn provision_start(
        &self,
        provision: ProvisionRequest,
        boot: &BootReporter,
        claim: &StartClaim,
    ) -> CloudResult<MachineView> {
        let view = self.fleet.provision_reported(provision, boot).await?;
        // No await between publication and retaining this exact receipt.
        if self.fleet.provider().managed_bootstrap().is_some() {
            claim
                .0
                .set(view.machine.clone())
                .map_err(|_| CloudError::BadState {
                    machine: view.machine.name.clone(),
                    state: "start claim already bound".into(),
                    op: "place",
                })?;
        }
        Ok(view)
    }

    async fn rollback_start(&self, view: &MachineView, reason: &str) {
        let result = if self.fleet.provider().managed_bootstrap().is_some() {
            self.fleet
                .cancel_claim(&view.agent, &view.machine, reason)
                .await
        } else {
            self.fleet.destroy(&view.agent, reason).await
        };
        if let Err(error) = result {
            tracing::warn!(%error, "placement cleanup needs reconciliation");
        }
    }

    /// Release only a managed member start that has not run its first turn.
    /// Keep the placement fenced until the API acknowledges the original claim.
    ///
    /// # Errors
    /// An uncertain cancellation requires reconciliation, not a name-only retry.
    pub async fn cancel_managed_start(
        &self,
        agent: AgentId,
        claim: &StartClaim,
        reason: &str,
    ) -> CloudResult<Option<String>> {
        let Some(machine) = claim.0.get() else {
            return Ok(None);
        };
        let _transfer = self.begin_transfer(agent)?;
        let hex = agent.to_hex();
        let placed = self.placements.lock().agents.get(&hex).cloned();
        if placed.as_ref().is_some_and(|p| p.machine != machine.name) {
            return Ok(None);
        }
        let removed = self.fleet.cancel_claim(&hex, machine, reason).await?;
        if let (Some(_), Some(placed)) = (&removed, placed) {
            record_placement(
                &self.ledger,
                &names::machine_ledger(&placed.zns),
                &PlacementPayload::new(
                    Placement::Cloud,
                    Placement::Local,
                    Some(placed.machine.clone()),
                ),
            )?;
            self.forget_placement(&hex, &placed.project)?;
        }
        Ok(removed)
    }
}
