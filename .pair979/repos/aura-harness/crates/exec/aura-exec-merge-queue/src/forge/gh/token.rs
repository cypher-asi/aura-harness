//! The token [`GhForge`] gives the queue's git ([`GitCredentials`]): the
//! one its `gh` uses, so a push signs in exactly as the PR calls do.
//!
//! Looked up on each call, in `gh`'s own order: the fixed token, the
//! token source (the Integrations panel's), `GH_TOKEN`, `GITHUB_TOKEN`,
//! then `gh auth token`. The last token found stays in memory, never on
//! disk: when a lookup fails (a keyring that doesn't answer), git gets
//! it again rather than nothing.

use super::GhForge;
use crate::credentials::{GitCredentials, GitToken};
use async_trait::async_trait;

/// The host every token of a [`GhForge`] is for.
const GITHUB_URL: &str = "https://github.com";

impl GhForge {
    /// The token `gh` would use now; `None` when it has none or `gh`
    /// can't say (logged, without the token).
    async fn lookup_git_token(&self) -> Option<GitToken> {
        let named = self
            .api_token()
            .or_else(|| (self.env)("GH_TOKEN").filter(|token| !token.trim().is_empty()))
            .or_else(|| (self.env)("GITHUB_TOKEN"));
        if let Some(token) = named.as_deref().and_then(GitToken::new) {
            return Some(token);
        }
        match self
            .gh(&["auth", "token", "--hostname", "github.com"], None)
            .await
        {
            Ok(printed) => GitToken::new(&printed),
            Err(error) => {
                tracing::debug!(%error, "gh has no token for the merge queue's git");
                None
            }
        }
    }

    fn remembered(&self) -> std::sync::MutexGuard<'_, Option<GitToken>> {
        self.git_token
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[async_trait]
impl GitCredentials for GhForge {
    fn url(&self) -> &str {
        GITHUB_URL
    }

    async fn git_token(&self) -> Option<GitToken> {
        match self.lookup_git_token().await {
            Some(token) => {
                *self.remembered() = Some(token.clone());
                Some(token)
            }
            None => {
                let kept = self.remembered().clone();
                if kept.is_some() {
                    tracing::debug!("gh gave no token; the merge queue's git keeps the last one");
                }
                kept
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
