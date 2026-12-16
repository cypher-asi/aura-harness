//! The merge queue runner's GitHub access (security step I8): its own
//! token, the only one with `workflows` and commit `statuses` write, in a
//! secret of its own ([`crate::names::repo_land_secret`], kept by
//! [`crate::repos::RepoSync::lander`]). Members' (agents') tokens lack
//! both, so only the runner can post the `aura/merge-queue` status a
//! protected target requires.
//!
//! The runner's machine lists both its secret and the members' one. Its
//! claim names its own; a node of an older build refuses that name ("which
//! is not a repository secret"), and is then claimed once more with the
//! members' secret, logged, so an older runner keeps landing until it gets
//! the hub's build.

use std::future::Future;

use aura_core_protocol::cloud::NodeRole;

use super::super::CloudHub;
use super::build::RunnerClaim;
use crate::boot::BootReporter;
use crate::error::CloudResult;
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
        let land = writer.lander().ensure(repo).await?.secret;
        Ok(RunnerSecrets { land, members })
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
