//! A [`RepoSync`]'s twins. Its read-only one ([`RepoSync::reader`]):
//! machines that only fetch, such as the build provider, get a
//! `contents: read` token in a secret of its own
//! ([`names::repo_read_secret`]), never the agents' write token. Its
//! lander ([`RepoSync::lander`]): the merge queue runner gets the only
//! token with `workflows` and `statuses` write
//! ([`names::repo_land_secret`]), held only on the runner's machine.
//!
//! ## Invariants
//!
//! - A reader mints only with [`RepoTokens::mint_read`], a lander only
//!   with [`RepoTokens::mint_land`].
//! - A twin shares its writer's provider, App, install and pins (the same
//!   [`super::Bindings`]), so it reaches the repository the writer pushes
//!   to, renamed or not; its tokens, secrets and backoff are its own.
//!
//! [`names::repo_read_secret`]: crate::names::repo_read_secret
//! [`names::repo_land_secret`]: crate::names::repo_land_secret

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;

use super::{RepoBinding, RepoSync};
use crate::github::{GithubError, RepoRef, RepoToken, RepoTokens};

/// What a [`RepoSync`]'s tokens may do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RepoAccess {
    /// The agents' (members'): contents and pull requests write.
    #[default]
    Write,
    /// `contents: read` alone.
    Read,
    /// The merge queue runner's ([`RepoSync::lander`]): contents, pull
    /// requests, workflows and commit statuses write
    /// ([`RepoTokens::mint_land`]).
    Land,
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
        self.twin(&self.reader, RepoAccess::Read)
    }

    /// The merge queue runner's twin of this sync
    /// ([`names::repo_land_secret`]), made on first use and kept: same
    /// provider, App, install and pins, its own secrets and tokens.
    ///
    /// [`names::repo_land_secret`]: crate::names::repo_land_secret
    #[must_use]
    pub fn lander(&self) -> Arc<RepoSync> {
        self.twin(&self.lander, RepoAccess::Land)
    }

    /// The twin kept in `slot`, with `access`, made on first use.
    fn twin(&self, slot: &Mutex<Option<Arc<RepoSync>>>, access: RepoAccess) -> Arc<RepoSync> {
        let mut twin = slot.lock();
        let twin = twin.get_or_insert_with(|| {
            Arc::new(RepoSync {
                bindings: self.bindings.clone(),
                provider: Arc::clone(&self.provider),
                tokens: self.tokens.clone(),
                install: self.install.clone(),
                access,
                reader: Mutex::new(None),
                lander: Mutex::new(None),
                repos: Mutex::new(HashMap::new()),
                gates: Mutex::new(HashMap::new()),
            })
        });
        Arc::clone(twin)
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
                tokens.mint_read(&binding.canonical, Some(binding.id)).await
            }
            (RepoAccess::Read, None) => tokens.mint_read(repo, None).await,
            (RepoAccess::Land, Some(binding)) => {
                tokens.mint_land(&binding.canonical, Some(binding.id)).await
            }
            (RepoAccess::Land, None) => tokens.mint_land(repo, None).await,
        }
    }
}
