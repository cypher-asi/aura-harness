//! A managed agent starts empty. Seed committed history over authenticated
//! node HTTP, not the desktop's provider, secrets, build or snapshot paths.
use super::*;
use crate::delta::HistoryBundle;
use crate::managed::model::{plan_for, revision, same_allocation};
use crate::managed::plan_account::PlanAsk;
use aura_config::BoxdToken;
use aura_core_types::AgentId;
use aura_launch::wire::{Code, Next, Phase};

pub(super) async fn prepare(
    request: &PlaceRequest,
    hex: &str,
    owner: &str,
    _install: &str,
    boot: &BootReporter,
) -> CloudResult<Prepared> {
    if !matches!(request.owner, aura_core_auth::Owner::Zid { .. }) {
        return Err(CloudError::declined(
            Phase::Authorize,
            Code::SignInRequired,
            Next::SignIn,
            "A cloud member needs a ZID account, and none is signed in here.",
        ));
    }
    let branch = workspace::agent_branch(&request.name, request.code.as_deref(), hex);
    boot.fact("branch", branch.clone());
    report_route(request.model.as_deref(), boot).await?;
    boot.skip(
        BootStage::Snapshot,
        "Aura API restores the verified main build; no project image",
    );
    let bundle = boot.run(BootStage::Repo, history(request)).await?;
    let hash = blake3::hash(format!("aura-owner:{}", request.owner).as_bytes()).to_hex();
    Ok(Prepared {
        branch,
        github: RepoShare::default(),
        base_commit: None,
        version: None,
        bundle: Some(bundle),
        provision: ProvisionRequest {
            agent: hex.into(),
            agent_zns: request.agent_zns.clone(),
            code: request.code.clone(),
            project: request.project_id.clone(),
            name: format!("aura-vm-{}", &hash[..32]),
            owner: owner.into(),
            model: request.model.clone(),
            origin: MachineOrigin::Fresh,
            seal: vec![],
            secrets: vec![],
            plans: vec![],
            vault_env: vec![],
            repo_secret: None,
            git: None,
            update_to: None,
        },
    })
}

/// Report the selected route, not a claim that the node has signed in.
async fn report_route(model: Option<&str>, boot: &BootReporter) -> CloudResult<()> {
    let Some(model) = model else {
        boot.skip(BootStage::Plans, "no model specified");
        return Ok(());
    };
    boot.run(BootStage::Plans, async {
        if model.trim().is_empty() {
            return Err(CloudError::declined(
                Phase::Plans,
                Code::ModelAccess,
                Next::None,
                "The selected model cannot run on a managed machine. Link its plan \
                 (`/login chatgpt` or `/login claude`) or choose a cloud model with `/model`.",
            ));
        }
        let route = match plan_for(model)? {
            Some(provider) => format!("{} plan", provider.label()),
            None => "Gateway".to_owned(),
        };
        boot.fact("plans", format!("{route} selected for {model}"));
        Ok(())
    })
    .await
}

async fn history(request: &PlaceRequest) -> CloudResult<HistoryBundle> {
    let dir = request.project_dir.clone();
    let clean = request.clean;
    let target = aura_exec_merge_queue::resolve_target(&dir).await;
    tokio::task::spawn_blocking(move || {
        if clean {
            let source = delta::build_source(&dir, &target)?;
            if source.upstream.is_none() && !source.start {
                return Err(CloudError::Repo {
                    project: dir,
                    message: "No published target for the cloud member; publish the branch first"
                        .into(),
                });
            }
            delta::bundle_source(&dir, &source)
        } else {
            delta::bundle_head(&dir)
        }
    })
    .await
    .map_err(|err| CloudError::io("prepare agent workspace", std::io::Error::other(err)))?
}

/// The machine or its model revision is not what the selection began
/// with: another turn, a wake or a reconnect got there first.
fn stale() -> CloudError {
    CloudError::declined(
        Phase::FirstTurn,
        Code::ModelAccess,
        Next::Retry,
        "This member's machine or its model revision changed while its model was being \
         selected, so nothing was sent to it. Its files are untouched.",
    )
}

/// This app will not seed an enrolled machine, for `why`.
fn recovery_declined(why: &str) -> CloudError {
    CloudError::declined(
        Phase::Sync,
        Code::RequestInvalid,
        Next::None,
        format!("This machine is enrolled for recovery and is not seeded from here: {why}."),
    )
}

impl CloudHub {
    fn bound_machine(&self, hex: &str) -> CloudResult<MachineView> {
        let view = self.fleet.view(hex).ok_or_else(|| CloudError::NotFound {
            what: "managed machine",
            name: hex.to_owned(),
        })?;
        if view.agent != hex
            || view
                .machine
                .labels
                .get(names::LABEL_AGENT)
                .map(String::as_str)
                != Some(hex)
            || !view
                .machine
                .labels
                .get("aura.generation")
                .is_some_and(|g| crate::build_cache::is_sha256(g))
        {
            return Err(stale());
        }
        Ok(view)
    }

    /// Return the optional bearer and authorized model revision for the node
    /// request. Only Gateway models need a bearer; both routes need the revision.
    ///
    /// # Errors
    /// If the agent is moving, has no matching managed machine, or its route is unavailable.
    pub async fn managed_model_token(
        &self,
        agent: AgentId,
        model: &str,
    ) -> CloudResult<(Option<BoxdToken>, u64)> {
        let _transfer = self.lock_transfer(agent)?;
        let provider = self
            .managed
            .as_ref()
            .ok_or(CloudError::NotOnManaged("model selection"))?;
        let hex = agent.to_hex();
        let view = self.bound_machine(&hex)?;
        let owner = provider.model_owner(&view)?;
        let expected = revision(&view.machine)?;
        // Verify access to the newly selected account before waking the VM.
        let member = hex.as_str();
        let plan = match plan_for(model)?.map(|kind| PlanAsk::new(kind, model, member)) {
            Some(ask) => Some(provider.owner_plan(owner.clone(), ask).await?),
            None => None,
        };
        let current = || -> CloudResult<MachineView> {
            let now = self.fleet.view(&hex).ok_or_else(stale)?;
            if provider.model_owner(&now)? != owner
                || !same_allocation(&view.machine, &now.machine)
                || revision(&now.machine)? != expected
            {
                return Err(stale());
            }
            Ok(now)
        };
        let state = current()?.state;
        if state.is_asleep() || state == crate::fleet::VmState::Claiming {
            self.fleet.ensure_awake(&hex).await?;
        }
        let awake = current()?;
        if !awake.state.is_awake() {
            return Err(stale());
        }
        let (next, token) = match provider.select_model(&awake.machine, expected, plan).await {
            Ok(selected) => selected,
            Err(err) => {
                self.fleet.refresh_model_revision(&awake).await;
                // As whoever refused it said it: the Aura API's failure
                // names its party, and is not this app's or boxd's.
                return Err(err);
            }
        };
        if provider.model_owner(&awake)? != owner || !self.fleet.record_model_revision(&awake, next)
        {
            return Err(stale());
        }
        Ok((token, next))
    }

    pub(super) async fn seed_managed(
        &self,
        request: &PlaceRequest,
        view: &MachineView,
        bundle: HistoryBundle,
        branch: &str,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        boot.run(BootStage::SyncFiles, async {
            // The node receives a bundle, not a GitHub clone. Do not seed an
            // enrolled slot from an unverified local project. The API separately
            // checks the exact completed seed; this hub is not grant authority.
            if view.machine.labels.contains_key("aura.recovery") {
                let dir = request.project_dir.clone();
                let repo = tokio::task::spawn_blocking(move || delta::origin_url(&dir))
                    .await
                    .ok()
                    .flatten()
                    .as_deref()
                    .and_then(RepoRef::from_remote)
                    .ok_or_else(|| recovery_declined("its project has no GitHub origin"))?;
                if !self.repo_sync().binding(&repo).await?.is_some_and(|b| {
                    b.id == 1_127_937_869 && b.canonical.full_name() == "cypher-asi/aura-harness"
                }) {
                    return Err(recovery_declined(
                        "its project is not the repository this machine is enrolled for",
                    ));
                }
            }
            let node = self.node(&view.agent)?;
            upload(&node, bundle, branch).await?;
            // The node runs the project's setup script on the checkout.
            setup::await_setup(&node, boot).await;
            Ok(())
        })
        .await?;
        boot.run(
            BootStage::ImportRecord,
            self.import_record(request, view, boot),
        )
        .await
    }
}

mod setup;
mod upload;
use upload::upload;

#[cfg(test)]
mod tests;
