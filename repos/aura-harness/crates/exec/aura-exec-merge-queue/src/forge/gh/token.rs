//! The token [`GhForge`] gives the queue's git ([`GitCredentials`]): the
//! one its `gh` uses, so a push signs in exactly as the PR calls do.
//!
//! Looked up in `gh`'s own order: the fixed token, the token source (the
//! Integrations panel's), `GH_TOKEN`, `GITHUB_TOKEN`, then `gh auth
//! token`. The first four cost nothing and are read on each call. `gh`
//! is a process, and git asks before every fetch, `ls-remote` and push,
//! so what it printed is kept ([`Kept`]) and `gh` runs again only when:
//!
//! - the token was read more than [`FRESH_FOR`] ago;
//! - `gh` had no token, or git was refused with the kept one
//!   ([`GitCredentials::token_refused`]), and it was last asked more
//!   than [`RETRY_AFTER`] ago: a new `gh auth login` is used within
//!   that time.
//!
//! The last token found stays in memory, never on disk: when a lookup
//! fails (a keyring that doesn't answer), git gets it again rather than
//! nothing.

use super::GhForge;
use crate::credentials::{GitCredentials, GitToken};
use async_trait::async_trait;
use std::time::{Duration, Instant};

/// The host every token of a [`GhForge`] is for.
const GITHUB_URL: &str = "https://github.com";
/// How long a token `gh` printed is used before `gh` is asked again.
const FRESH_FOR: Duration = Duration::from_secs(5 * 60);
/// How long after asking `gh` it is asked again when it had no token,
/// or git was refused with the one it gave.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// What `gh auth token` last said, shared by a forge's clones.
#[derive(Default)]
pub(super) struct Kept {
    /// The last token found, by any means
    token: Option<GitToken>,
    /// When `gh` was last asked; `None` before the first time
    asked: Option<Instant>,
    /// `gh` gave `token` then, and git wasn't refused with it since
    trusted: bool,
    /// Time added to how long ago `gh` was asked (tests; else zero)
    aged: Duration,
}

impl Kept {
    /// Whether `gh` need not be asked at `now`: [`Self::token`] stands.
    fn stands(&self, now: Instant) -> bool {
        let limit = if self.trusted { FRESH_FOR } else { RETRY_AFTER };
        self.asked
            .is_some_and(|asked| now.saturating_duration_since(asked) + self.aged < limit)
    }

    /// As if `gh` was last asked `by` earlier (tests).
    #[cfg(test)]
    pub(super) fn age(&mut self, by: Duration) {
        self.aged += by;
    }
}

impl GhForge {
    /// The token that takes no process to find: the fixed one, the
    /// source's, `GH_TOKEN`, then `GITHUB_TOKEN`.
    fn named_git_token(&self) -> Option<GitToken> {
        let named = self
            .api_token()
            .or_else(|| (self.env)("GH_TOKEN").filter(|token| !token.trim().is_empty()))
            .or_else(|| (self.env)("GITHUB_TOKEN"));
        named.as_deref().and_then(GitToken::new)
    }

    /// The token `gh` is signed in with now; `None` when it has none or
    /// can't say (logged, without the token).
    async fn ask_gh(&self) -> Option<GitToken> {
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

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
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
        if let Some(token) = self.named_git_token() {
            self.kept().token = Some(token.clone());
            return Some(token);
        }
        {
            let kept = self.kept();
            if kept.stands(Instant::now()) {
                return kept.token.clone();
            }
        }
        // Two calls at once may both ask: the second answer replaces
        // the first, and both are what `gh` said.
        let found = self.ask_gh().await;
        let mut kept = self.kept();
        kept.asked = Some(Instant::now());
        kept.aged = Duration::ZERO;
        kept.trusted = found.is_some();
        match found {
            Some(token) => kept.token = Some(token),
            None if kept.token.is_some() => {
                tracing::debug!("gh gave no token; the merge queue's git keeps the last one");
            }
            None => {}
        }
        kept.token.clone()
    }

    fn token_refused(&self, token: &GitToken) {
        let mut kept = self.kept();
        if kept.token.as_ref() == Some(token) {
            kept.trusted = false;
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
