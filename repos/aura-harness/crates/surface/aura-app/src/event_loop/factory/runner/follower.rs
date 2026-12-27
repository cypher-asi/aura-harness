//! Git lease evidence on a cloud hub uses a verified repository pin and
//! the hub's own signed read grant. A missing grant must never cause a
//! fallback to a desktop keychain, GitHub CLI login or local Git helper.

use aura_engine_cloud::github::RepoRef;
use aura_exec_merge_queue::credentials::{GitCredentials, GitToken};
use aura_exec_merge_queue::forge::{origin_slug, GhForge, RepoSlug};
use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use std::path::PathBuf;
use std::sync::Arc;

use super::{hub_owner, PlacementMode, RepoPaths};

pub(super) fn lease(
    repo: &RepoPaths,
    forge: Option<Arc<GhForge>>,
    placement: PlacementMode,
) -> RemoteLease {
    let make = |remote: &str| {
        RemoteLease::new(
            repo.top.clone(),
            remote,
            &hub_owner(repo),
            LeaseTimes::default(),
        )
    };
    match forge {
        Some(forge) if placement == PlacementMode::Follower => {
            let reader = LeaseReader {
                top: repo.top.clone(),
                slug: forge.slug().clone(),
            };
            // A checkout may use SSH or embed a login. A grant always uses
            // a clean HTTPS destination pinned to the original GitHub slug.
            make(&reader.remote()).with_git_credentials(Arc::new(reader))
        }
        Some(forge) => make("origin").with_git_credentials(forge),
        None => make("origin"),
    }
}

struct LeaseReader {
    top: PathBuf,
    slug: RepoSlug,
}

impl LeaseReader {
    fn remote(&self) -> String {
        format!("https://github.com/{}.git", self.slug)
    }

    async fn current_repo(&self) -> Option<RepoRef> {
        let slug = origin_slug(&self.top).await?;
        (slug == self.slug).then_some(RepoRef {
            owner: slug.owner,
            name: slug.name,
        })
    }
}

#[async_trait::async_trait]
impl GitCredentials for LeaseReader {
    fn url(&self) -> &str {
        "https://github.com"
    }

    fn requires_lease_token(&self) -> bool {
        true
    }

    async fn git_token(&self) -> Option<GitToken> {
        let cloud = super::cloud()?;
        let repo = self.current_repo().await?;
        cloud.runner_lease_token(&repo).await.ok()
    }
}

#[cfg(test)]
mod tests;
