//! Placing an agent on a cloud machine: its project snapshot and GitHub
//! repository share.

use std::sync::Arc;

use crate::fleet::{MachineView, ProvisionRequest};
use crate::github::{BotIdentity, RepoRef};
use crate::machine_env::{MachineEnv, WORKSPACE_DIR};
use crate::repos::RepoStatus;
use crate::workspace::{self};
use crate::{delta, names, BootReporter, BootStage, CloudError, CloudResult, MachineOrigin};
use aura_core_protocol::cloud::{GitClaim, PlanTemplate};
use aura_core_types::{Placement, PlacementPayload, VmSource};

use super::store::record_placement;

use super::{CloudHub, PlaceRequest, PlacedAgent, RepoShare};

mod managed;
#[cfg(test)]
mod offline_tests;
mod start;
pub use start::StartClaim;

impl CloudHub {
    /// An offline or untracked machine must not get a second writer.
    async fn check_new_placement(&self, request: &PlaceRequest, hex: &str) -> CloudResult<()> {
        let retained = self.offline_handback(request)?;
        if let Some(provider) = &self.managed {
            let name = retained.as_ref().map(|p| p.machine.as_str());
            return match provider.placement_blocker(&request.owner, name, hex).await {
                Ok(Some(machine)) if name.is_some() => Err(CloudError::AlreadyHasMachine {
                    agent: request.name.clone(),
                    machine,
                }),
                Ok(Some(_)) => Err(provider.occupied("").await),
                Err(CloudError::SlotOccupied(origin)) => Err(provider.occupied(&origin).await),
                Err(error) => Err(error),
                Ok(None) => Ok(()),
            };
        }
        if let Some(placed) = retained {
            if let Some(machine) = self.retained_machine(&placed).await? {
                return Err(CloudError::AlreadyHasMachine {
                    agent: request.name.clone(),
                    machine,
                });
            }
        }
        let listed = self.fleet.machine_listed_for(hex).await;
        if let Some(machine) = listed? {
            tracing::warn!(agent = %hex, %machine, "the agent already has a machine this hub has no placement for");
            return Err(CloudError::AlreadyHasMachine {
                agent: request.name.clone(),
                machine,
            });
        }
        Ok(())
    }

    /// Give the new machine the repository's name as verified now, when a
    /// refresh changed it after the machine got its own.
    async fn catch_up_rename(&self, view: &MachineView, github: &RepoShare) -> CloudResult<()> {
        let Some(original) = &github.repo else {
            return Ok(());
        };
        let Some(binding) = self.repo_sync().binding(original).await? else {
            return Ok(());
        };
        if github.canonical.as_ref() == Some(&binding.canonical) {
            return Ok(());
        }
        self.deliver_name(&view.machine.name, WORKSPACE_DIR, original, &binding)
            .await
    }

    /// Share the owner's plans and the project's repository, pick what
    /// the machine starts from, and say how to make it.
    async fn prepare(
        &self,
        request: &PlaceRequest,
        hex: &str,
        owner_tag: &str,
        boot: &BootReporter,
    ) -> CloudResult<Prepared> {
        if self.managed.is_some() {
            return managed::prepare(request, hex, owner_tag, self.fleet.install(), boot).await;
        }
        let parent = self.fork_parent(request);
        let (mut secrets, plans) = self.share_plans(request, owner_tag, boot).await?;
        let vault_env = self.share_vault(request, hex).await;
        secrets.extend(vault_env.iter().map(|env| env.secret.clone()));
        let branch = workspace::agent_branch(&request.name, request.code.as_deref(), hex);
        boot.fact("branch", branch.clone());
        let github = self.share_repo(request, boot).await?;
        let mut git = Self::git_claim(
            Some(&branch),
            github.canonical.as_ref(),
            github.secret.clone(),
            github.identity.as_ref(),
        );
        self.add_commit_credit(&mut git, request.code.as_deref(), github.identity.as_ref());
        let start = self.machine_start(parent.as_deref(), request, boot).await?;
        let provision = ProvisionRequest {
            agent: hex.to_string(),
            agent_zns: request.agent_zns.clone(),
            code: request.code.clone(),
            project: request.project_id.clone(),
            name: names::machine_name(request.code.as_deref(), &request.agent),
            origin: start.origin,
            seal: start.seal,
            owner: owner_tag.to_string(),
            model: None,
            secrets,
            plans,
            vault_env,
            repo_secret: github.secret.clone(),
            git,
            update_to: self.build_to_install(start.aura_build.as_deref()).await,
        };
        Ok(Prepared {
            provision,
            branch,
            github,
            bundle: None,
            base_commit: start.base_commit,
            version: start.version,
        })
    }

    /// The parent machine to fork, if any. A fork inherits its parent's
    /// plan secrets: only within one user.
    fn fork_parent(&self, request: &PlaceRequest) -> Option<String> {
        request
            .fork_from
            .filter(|parent| self.owner_of(*parent).as_ref() == Some(&request.owner))
            .map(|parent| parent.to_hex())
            .filter(|parent| self.config.fork_on_spawn && self.fleet.has(parent))
    }

    /// The owner's plan secrets and templates for a new machine; none when
    /// they can't be set.
    async fn share_plans(
        &self,
        request: &PlaceRequest,
        owner_tag: &str,
        boot: &BootReporter,
    ) -> CloudResult<(Vec<String>, Vec<PlanTemplate>)> {
        let Some(sync) = self.plan_sync() else {
            boot.skip(BootStage::Plans, "no plan sign-ins here");
            return Ok((Vec::new(), Vec::new()));
        };
        boot.run(BootStage::Plans, async {
            let ensured = boot
                .wait(
                    BootStage::Plans,
                    "boxd is storing the plan sign-ins as machine secrets",
                    None,
                    sync.ensure_owner(&request.owner),
                )
                .await;
            Ok::<_, CloudError>(match ensured {
                Ok(secrets) => {
                    let plans = sync.templates(&request.owner);
                    boot.fact("plans", format!("{} plan sign-in(s) shared", plans.len()));
                    (secrets, plans)
                }
                Err(err) => {
                    tracing::warn!(owner = %owner_tag, error = %err, "could not set the plan secrets; the machine gets no plans");
                    boot.log(BootStage::Plans, true, format!("no plans for this machine: {err}"));
                    (Vec::new(), Vec::new())
                }
            })
        })
        .await
    }

    /// What the new machine starts from: the parent's machine when
    /// forking, else the project snapshot.
    async fn machine_start(
        &self,
        parent: Option<&str>,
        request: &PlaceRequest,
        boot: &BootReporter,
    ) -> CloudResult<MachineStart> {
        if let Some(parent_view) = parent.and_then(|p| self.fleet.view(p)) {
            boot.skip(
                BootStage::Snapshot,
                format!("forking the parent's machine {}", parent_view.machine.name),
            );
            return Ok(MachineStart {
                origin: MachineOrigin::Fork(parent_view.machine.name.clone()),
                base_commit: None,
                version: None,
                seal: vec![parent_view.agent.clone()],
                aura_build: None,
            });
        }
        let record = boot
            .run(BootStage::Snapshot, self.project_snapshot(request, boot))
            .await?;
        Ok(MachineStart {
            origin: MachineOrigin::Snapshot(record.name),
            base_commit: record.commit,
            version: Some(record.version),
            seal: Vec::new(),
            aura_build: record.aura_build,
        })
    }

    /// Record the move on the machine ledger and keep `placed` here.
    fn commit_placement(
        self: &Arc<Self>,
        hex: &str,
        placed: &PlacedAgent,
        view: &MachineView,
        owner_tag: String,
    ) -> CloudResult<()> {
        record_placement(
            &self.ledger,
            &names::machine_ledger(&placed.zns),
            &PlacementPayload::new(
                Placement::Local,
                Placement::Cloud,
                Some(view.machine.name.clone()),
            )
            .with_owner(Some(owner_tag)),
        )?;
        {
            let mut placements = self.placements.lock();
            let mut next = placements.clone();
            next.offline.remove(hex);
            next.archives.remove(hex);
            next.allocations.remove(hex);
            if let Some(generation) = view.machine.labels.get("aura.generation") {
                next.allocations.insert(hex.to_owned(), generation.clone());
            }
            next.agents.insert(hex.to_string(), placed.clone());
            self.write_placements(&next)?;
            *placements = next;
            self.finish_handback(hex);
        }
        self.place_in_directory(hex, placed, view);
        self.open_link(hex);
        Ok(())
    }

    /// Hand the project's GitHub token to boxd as the repository's
    /// secret. Never fails placement: without a token the agent still
    /// commits on its branch, and pulls bring the commits back.
    pub(super) async fn share_repo(
        &self,
        request: &PlaceRequest,
        boot: &BootReporter,
    ) -> CloudResult<RepoShare> {
        let dir = request.project_dir.clone();
        let url = tokio::task::spawn_blocking(move || delta::origin_url(&dir))
            .await
            .ok()
            .flatten();
        let Some(repo) = url.as_deref().and_then(RepoRef::from_remote) else {
            let why = if url.is_some() {
                "origin is not on GitHub"
            } else {
                "the project has no origin"
            };
            boot.skip(
                BootStage::Repo,
                format!("{why}: the agent's commits come back with pulls"),
            );
            return Ok(RepoShare::default());
        };
        boot.run(BootStage::Repo, self.share_github_repo(repo, boot))
            .await
    }

    /// [`Self::share_repo`] once origin is known to be `repo` on GitHub.
    async fn share_github_repo(
        &self,
        repo: RepoRef,
        boot: &BootReporter,
    ) -> CloudResult<RepoShare> {
        boot.fact("repository", repo.full_name());
        let sync = self.repo_sync();
        let ensured = boot
            .wait(
                BootStage::Repo,
                format!("boxd is storing the GitHub token for {repo} as a machine secret"),
                None,
                sync.ensure(&repo),
            )
            .await;
        let status = match ensured {
            Ok(status) => status,
            Err(err) => {
                tracing::warn!(repo = %repo, error = %err, "could not set the repository secret; the machine gets no GitHub access");
                boot.log(
                    BootStage::Repo,
                    true,
                    format!("no GitHub access for this machine: {err}"),
                );
                return Ok(RepoShare {
                    canonical: Some(repo.clone()),
                    repo: Some(repo.clone()),
                    ..RepoShare::default()
                });
            }
        };
        report_repo_status(&repo, &status, boot);
        // Only ask GitHub who the bot is when it answered just now.
        let identity = if status.linked || status.install_url.is_some() {
            sync.identity().await
        } else {
            None
        };
        let canonical = sync
            .binding(&repo)
            .await?
            .map_or_else(|| repo.clone(), |binding| binding.canonical);
        Ok(RepoShare {
            canonical: Some(canonical),
            repo: Some(repo.clone()),
            secret: Some(status.secret),
            identity,
        })
    }

    /// What a node is told about git: the agent's branch, and the
    /// repository it pushes to as the App's bot.
    pub(super) fn git_claim(
        branch: Option<&str>,
        repo: Option<&RepoRef>,
        secret: Option<String>,
        identity: Option<&BotIdentity>,
    ) -> Option<GitClaim> {
        Some(GitClaim {
            branch: branch?.to_string(),
            remote_url: repo.map(RepoRef::https_url),
            env: secret,
            placeholder: None,
            author_name: identity.map(BotIdentity::login),
            author_email: identity.map(BotIdentity::email),
            credit: None,
        })
    }
}

/// The stages placing an agent goes through.
const PLACE_STAGES: [BootStage; 10] = [
    BootStage::CheckPlacement,
    BootStage::Plans,
    BootStage::Repo,
    BootStage::Snapshot,
    BootStage::Quota,
    BootStage::Create,
    BootStage::Configure,
    BootStage::Claim,
    BootStage::SyncFiles,
    BootStage::ImportRecord,
];

/// What [`CloudHub::prepare`] made ready for a new machine.
struct Prepared {
    provision: ProvisionRequest,
    /// A managed node receives committed history directly, never a VM snapshot.
    bundle: Option<delta::HistoryBundle>,
    /// The agent's branch.
    branch: String,
    github: RepoShare,
    /// The commit the machine's files are at, when made from the project
    /// snapshot.
    base_commit: Option<String>,
    /// The version of the project snapshot chosen for it.
    version: Option<u64>,
}

/// What a new machine starts from.
struct MachineStart {
    origin: MachineOrigin,
    /// The commit its files are at, when made from the project snapshot.
    base_commit: Option<String>,
    /// The version of the project snapshot it is made from, as chosen.
    version: Option<u64>,
    /// Agents sealed on the machine it starts from.
    seal: Vec<String>,
    /// The aura build the snapshot it is made from has, when known.
    aura_build: Option<String>,
}

/// Warn when boxd made `view`'s machine from another version of its
/// snapshot than the `chosen` one: a build in the background saved a new
/// one meanwhile, so its files may be at another commit than the one its
/// sync starts from.
fn warn_if_not_chosen(view: &MachineView, chosen: Option<u64>) {
    let Some(VmSource::Snapshot {
        name,
        version: Some(made),
    }) = &view.machine.source
    else {
        return;
    };
    if let Some(chosen) = chosen.filter(|chosen| *chosen != u64::from(*made)) {
        tracing::warn!(machine = %view.machine.name, snapshot = %name, chosen, made, "the machine was made from another version of its snapshot than the one chosen");
    }
}

/// Show the machine's workspace and env allowlist.
fn report_env(view: &MachineView, boot: &BootReporter) {
    let env = MachineEnv::for_agent(view.machine.vcpu).into_map();
    boot.fact("workspace", WORKSPACE_DIR);
    boot.fact(
        "env",
        format!(
            "{} (allowlist)",
            env.keys().map(String::as_str).collect::<Vec<_>>().join(" ")
        ),
    );
}

/// Show whether the repository's token was shared.
fn report_repo_status(repo: &RepoRef, status: &RepoStatus, boot: &BootReporter) {
    if status.linked {
        boot.fact(
            "github",
            "token shared; the App's bot pushes and opens pull requests",
        );
    } else {
        let notice = match (&status.install_url, &status.error) {
            (Some(url), _) => format!("GitHub App not installed on {repo}: {url}"),
            (None, Some(error)) => format!("no GitHub token for {repo}: {error}"),
            (None, None) => format!("no GitHub token for {repo}"),
        };
        boot.log(BootStage::Repo, true, notice);
        boot.fact(
            "github",
            "no token; the agent's commits come back with pulls",
        );
    }
}

/// What is kept here about `request`'s agent once it runs on `view`.
fn placed_agent(
    request: &PlaceRequest,
    view: &MachineView,
    branch: String,
    repo: Option<RepoRef>,
) -> PlacedAgent {
    PlacedAgent {
        zns: request.agent_zns.clone(),
        name: request.name.clone(),
        code: request.code.clone(),
        project: request.project_id.clone(),
        project_dir: request.project_dir.clone(),
        machine: view.machine.name.clone(),
        region: Some(view.machine.region.clone()),
        owner: Some(request.owner.clone()),
        owner_name: request.owner_name.clone(),
        branch: Some(branch),
        repo,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    }
}
