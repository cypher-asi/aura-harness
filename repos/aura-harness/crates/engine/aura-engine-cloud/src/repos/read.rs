//! A [`RepoSync`]'s read-only twin ([`RepoSync::reader`]): machines that
//! only fetch, such as the build provider, get a `contents: read` token
//! in a secret of its own ([`names::repo_read_secret`]), never the
//! agents' write token.
//!
//! ## Invariants
//!
//! - A reader mints only with [`RepoTokens::mint_read`].
//! - It shares its writer's provider, App, install and pins (the same
//!   [`super::Bindings`]), so it fetches the repository the writer pushes
//!   to, renamed or not; its tokens, secrets and backoff are its own.
//!
//! [`names::repo_read_secret`]: crate::names::repo_read_secret

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;

use super::{RepoBinding, RepoSync};
use crate::github::{GithubError, RepoRef, RepoToken, RepoTokens};

/// What a [`RepoSync`]'s tokens may do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RepoAccess {
    /// The agents': contents, pull requests and workflows write.
    #[default]
    Write,
    /// `contents: read` alone.
    Read,
}

impl RepoSync {
    /// What this sync's tokens may do.
    #[must_use]
    pub fn access(&self) -> RepoAccess {
        self.access
    }

    /// The read-only twin of this sync, made on first use and kept: same
    /// provider, App, install and pins, its own secrets and tokens.
    #[must_use]
    pub fn reader(&self) -> Arc<RepoSync> {
        let mut reader = self.reader.lock();
        let reader = reader.get_or_insert_with(|| {
            Arc::new(RepoSync {
                bindings: self.bindings.clone(),
                provider: Arc::clone(&self.provider),
                tokens: self.tokens.clone(),
                install: self.install.clone(),
                access: RepoAccess::Read,
                reader: Mutex::new(None),
                repos: Mutex::new(HashMap::new()),
                gates: Mutex::new(HashMap::new()),
            })
        });
        Arc::clone(reader)
    }

    /// The repositories this sync holds state for, to keep fresh.
    #[must_use]
    pub fn synced(&self) -> Vec<RepoRef> {
        let mut repos: Vec<RepoRef> = self.repos.lock().keys().cloned().collect();
        repos.sort();
        repos
    }

    /// A token for `repo` as this sync's access allows, restricted to the
    /// pinned id when there is a pin.
    pub(super) async fn mint_token(
        &self,
        tokens: &dyn RepoTokens,
        repo: &RepoRef,
        pinned: Option<&RepoBinding>,
    ) -> Result<RepoToken, GithubError> {
        match (self.access, pinned) {
            (RepoAccess::Write, Some(binding)) => {
                tokens.mint_id(&binding.canonical, binding.id).await
            }
            (RepoAccess::Write, None) => tokens.mint(repo).await,
            (RepoAccess::Read, Some(binding)) => {
                tokens
                    .mint_read(&binding.canonical, Some(binding.id))
                    .await
            }
            (RepoAccess::Read, None) => tokens.mint_read(repo, None).await,
        }
    }
}
