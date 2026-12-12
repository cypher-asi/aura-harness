//! A [`RepoSync`]'s twins. Its read-only one ([`RepoSync::reader`]):
//! machines that only fetch, such as the build provider, get a
//! `contents: read` token in a secret of its own
//! ([`names::repo_read_secret`]), never the agents' write token. Its
//! lander ([`RepoSync::lander`]): the merge queue runner gets the only
//! token with `workflows` write ([`names::repo_land_secret`]).
//!
//! ## Invariants
//!
//! - A reader mints only with [`RepoTokens::mint_read`], a lander only
//!   with [`RepoTokens::mint_land`].
//! - A twin shares its writer's provider, install and pins (the same
//!   [`super::Bindings`]), so it reaches the repository the writer pushes
//!   to, renamed or not; its tokens, secrets and backoff are its own. A
//!   reader mints with the members' App. A lander mints with the runner's
//!   own App when one is set ([`RepoSync::with_land_tokens`]), so GitHub
//!   tells the runner from the members and a ruleset can let only it
//!   update the target; without one, with the members' App.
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
    /// requests and workflows write ([`RepoTokens::mint_land`]).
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
    /// provider, install and pins, its own secrets and tokens, minted with
    /// the runner's own App when there is one.
    ///
    /// [`names::repo_land_secret`]: crate::names::repo_land_secret
    #[must_use]
    pub fn lander(&self) -> Arc<RepoSync> {
        self.twin(&self.lander, RepoAccess::Land)
    }

    /// This sync, its lander minting with `tokens`, the merge queue
    /// runner's own GitHub App (`None`: the members' App). Set it before
    /// the lander is first made.
    #[must_use]
    pub fn with_land_tokens(mut self, tokens: Option<Arc<dyn RepoTokens>>) -> Self {
        self.land_tokens = tokens;
        self
    }

    /// The members' App's tokens, when one is configured.
    pub(crate) fn tokens(&self) -> Option<Arc<dyn RepoTokens>> {
        self.tokens.clone()
    }

    /// The runner's own App's tokens, when it has one.
    pub(crate) fn land_tokens(&self) -> Option<Arc<dyn RepoTokens>> {
        self.land_tokens.clone()
    }

    /// Whether the merge queue runner has a GitHub App of its own, apart
    /// from the members'.
    #[must_use]
    pub fn runner_has_own_app(&self) -> bool {
        self.land_tokens.is_some()
    }

    /// The twin kept in `slot`, with `access`, made on first use.
    fn twin(&self, slot: &Mutex<Option<Arc<RepoSync>>>, access: RepoAccess) -> Arc<RepoSync> {
        let tokens = match (access, &self.land_tokens) {
            (RepoAccess::Land, Some(own)) => Some(Arc::clone(own)),
            _ => self.tokens.clone(),
        };
        let mut twin = slot.lock();
        let twin = twin.get_or_insert_with(|| {
            Arc::new(RepoSync {
                bindings: self.bindings.clone(),
                provider: Arc::clone(&self.provider),
                tokens,
                land_tokens: None,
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
