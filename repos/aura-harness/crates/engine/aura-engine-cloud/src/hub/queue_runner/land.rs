//! The merge queue runner's GitHub access (security step I8): its own
//! token, the only one with `workflows` write, in a secret of its own
//! ([`crate::names::repo_land_secret`], kept by
//! [`crate::repos::RepoSync::lander`]). Members' (agents') tokens lack it.
//!
//! The runner's machine lists both its secret and the members' one. Its
//! claim names its own; a node of an older build refuses that name ("which
//! is not a repository secret"), and is then claimed once more with the
//! members' secret, logged, so an older runner keeps landing until it gets
//! the hub's build.
//!
//! With `AURA_GITHUB_RUNNER_APP_ID` set, the runner's token comes from an
//! App of its own ([`crate::repos::RepoSync::with_land_tokens`]), so GitHub
//! sees it apart from the members and a ruleset can let only it update
//! the target. That App not installed on the repository stops the start
//! with its install link: the runner never falls back to the members' App
//! for its own secret.

use std::future::Future;

use aura_core_protocol::cloud::NodeRole;

use super::super::CloudHub;
use super::build::RunnerClaim;
use crate::boot::BootReporter;
use crate::error::{CloudError, CloudResult};
use crate::github::{BotIdentity, RepoRef};
use crate::provider::MachineInfo;
use crate::repos::RepoBinding;

/// The repository secrets the runner's machine lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RunnerSecrets {
    /// Its own ([`crate::names::repo_land_secret`]), which its claim names
    pub(super) land: String,
    /// The members' ([`crate::names::repo_secret`]), which only an older
    /// runner node falls back to
    pub(super) members: String,
}

impl RunnerSecrets {
    /// Both, the runner's own first, as its machine lists them.
    pub(super) fn both(&self) -> Vec<String> {
        vec![self.land.clone(), self.members.clone()]
    }
}

/// What the runner's git claim names besides its secret: the branch it
/// lands on, the repository's verified binding and the App's bot.
pub(super) type ClaimAccess<'a> = (&'a str, &'a RepoBinding, Option<&'a BotIdentity>);

impl CloudHub {
    /// `repo`'s secrets for its runner, both synced now: the members'
    /// first, which pins the repository, then the runner's own under it.
    ///
    /// # Errors
    /// When boxd refuses a secret, or the pin is refused.
    pub(super) async fn runner_secrets(&self, repo: &RepoRef) -> CloudResult<RunnerSecrets> {
        let writer = self.repo_sync();
        let members = writer.ensure(repo).await?.secret;
        let lander = writer.lander();
        let land = lander.ensure(repo).await?;
        if writer.runner_has_own_app() && !land.linked {
            return Err(own_app_unlinked(repo, &land));
        }
        Ok(RunnerSecrets {
            land: land.secret,
            members,
        })
    }

    /// The bot the runner's git commits as: its own App's when it has one.
    pub(super) async fn runner_identity(&self) -> Option<BotIdentity> {
        self.repo_sync().lander().identity().await
    }

    /// Claim the runner's `machine` ([`Self::claim_runner`]) with its own
    /// secret, falling back to the members' ([`claim_with_fallback`]).
    pub(super) async fn claim_landing(
        &self,
        machine: &MachineInfo,
        (target, binding, identity): ClaimAccess<'_>,
        secrets: &RunnerSecrets,
        quiet: bool,
        boot: &BootReporter,
    ) -> CloudResult<RunnerClaim> {
        let hub = self;
        let claim = move |secret: String| {
            let canonical = Some(&binding.canonical);
            let git = Self::git_claim(Some(target), canonical, Some(secret), identity);
            hub.claim_runner(machine, git, NodeRole::Runner, quiet, boot)
        };
        claim_with_fallback(secrets, claim).await
    }
}

/// Why the runner can't start: its own App gave no token for `repo`.
fn own_app_unlinked(repo: &RepoRef, land: &crate::repos::RepoStatus) -> CloudError {
    let why = land.error.as_deref().unwrap_or("no token");
    let install = land
        .install_url
        .as_deref()
        .map(|url| format!("; install it on {repo} at {url}"))
        .unwrap_or_default();
    CloudError::Repo {
        project: repo.full_name().into(),
        message: format!(
            "the merge queue runner's GitHub App (AURA_GITHUB_RUNNER_APP_ID) gave no token: {why}{install}"
        ),
    }
}

/// `claim` with `secrets.land`; when that fails (an older node refuses
/// the name), logged, `claim` once more with `secrets.members`. When that
/// fails too, the first error.
pub(super) async fn claim_with_fallback<T, F, Fut>(
    secrets: &RunnerSecrets,
    mut claim: F,
) -> CloudResult<T>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = CloudResult<T>>,
{
    let first = match claim(secrets.land.clone()).await {
        Ok(claimed) => return Ok(claimed),
        Err(error) => error,
    };
    tracing::warn!(land = %secrets.land, members = %secrets.members, error = %first, "The merge queue runner's node refused its own GitHub secret (an older build?); claiming it with the members' secret");
    claim(secrets.members.clone()).await.map_err(|second| {
        tracing::warn!(error = %second, "The merge queue runner's claim with the members' GitHub secret failed too");
        first
    })
}
