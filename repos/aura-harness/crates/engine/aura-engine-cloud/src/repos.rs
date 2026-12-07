//! Repository tokens for cloud machines: one boxd host-bound secret per
//! GitHub repository cloud agents work on.
//!
//! Each repository gets an unattached boxd secret ([`names::repo_secret`])
//! bound to `github.com` and `api.github.com`, holding a GitHub App
//! installation token for that repository alone ([`crate::github`]). A
//! machine lists its project's repository secret, so git and `gh` there
//! hold only a `bxds_` placeholder and boxd's egress proxy puts the real
//! token into requests to GitHub.
//!
//! [`RepoSync`] keeps the values fresh: installation tokens last an hour,
//! and [`RepoSync::tick`] re-mints one when it expires within
//! [`REPO_MARGIN_SECS`]. Rotation keeps the placeholder, so running
//! machines use the new token on their next request.
//!
//! ## Invariants
//!
//! - Tokens never enter a machine; only this hub sees them, and they are
//!   never logged (only a hash is kept).
//! - A repository the App can't reach (not configured here, not
//!   installed there) holds [`UNLINKED`], so the name always resolves
//!   and a later install reaches running machines on a later tick.
//! - One repository's failing mint backs off alone; others keep syncing.

mod binding;
pub use binding::RepoBinding;
use binding::{refused, validate, Bindings};

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aura_core_types::time::now_ms;
use parking_lot::Mutex;

use crate::error::CloudResult;
use crate::github::{BotIdentity, GithubError, RepoRef, RepoToken, RepoTokens};
use crate::names;
use crate::provider::{HostSecret, VmProvider};

/// Value of the secret of a repository the App can't reach.
pub const UNLINKED: &str = crate::plans::UNLINKED;
/// Re-mint tokens that expire within this, so a fresh one is in boxd
/// well before the old one stops working, and a machine left working
/// while no hub runs has at least this long of it.
pub const REPO_MARGIN_SECS: i64 = 30 * 60;
/// The hosts a repository secret is sent to: git over https, and the
/// REST API `gh` calls.
pub const REPO_HOSTS: [&str; 2] = ["github.com", "api.github.com"];
/// Longest backoff after a repository's mint fails. Shorter than plans':
/// installing the App is a user action whose result should show soon.
const MAX_BACKOFF: Duration = Duration::from_secs(10 * 60);
/// Shown when no App is configured here.
const NOT_CONFIGURED: &str =
    "no GitHub App is configured here (AURA_GITHUB_APP_ID, AURA_GITHUB_APP_PRIVATE_KEY_PATH)";

/// One repository's state, for the HOST tab and notices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoStatus {
    /// The repository.
    pub repo: RepoRef,
    /// Its secret's name.
    pub secret: String,
    /// Whether the secret holds a token (not [`UNLINKED`]).
    pub linked: bool,
    /// When that token expires, Unix milliseconds.
    pub expires_at_ms: Option<u64>,
    /// When the secret was last set, Unix milliseconds.
    pub synced_ms: Option<u64>,
    /// Why the last sync gave no token, if it gave none.
    pub error: Option<String>,
    /// Where to install the App, when it isn't installed on the repo.
    pub install_url: Option<String>,
}

#[derive(Default)]
struct RepoState {
    /// Hash of the value the secret holds now.
    hash: Option<[u8; 32]>,
    expires_at_ms: Option<u64>,
    synced_ms: Option<u64>,
    failures: u32,
    retry_at: Option<Instant>,
    error: Option<String>,
    install_url: Option<String>,
}

/// Keeps every placed project's repository secret in boxd.
pub struct RepoSync {
    bindings: Bindings,
    provider: Arc<dyn VmProvider>,
    /// `None` when no App is configured: every secret holds [`UNLINKED`].
    tokens: Option<Arc<dyn RepoTokens>>,
    install: String,
    repos: Mutex<HashMap<RepoRef, RepoState>>,
    /// One sync per repository at a time.
    gates: Mutex<HashMap<RepoRef, Arc<tokio::sync::Mutex<()>>>>,
}

impl std::fmt::Debug for RepoSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RepoSync")
            .field("install", &self.install)
            .field("configured", &self.tokens.is_some())
            .finish_non_exhaustive()
    }
}

fn hash(value: &str) -> [u8; 32] {
    *blake3::hash(value.as_bytes()).as_bytes()
}

/// What a mint sets a repository's secret to, and how it went.
struct Minted {
    value: zeroize::Zeroizing<String>,
    expires_at_ms: Option<u64>,
    /// Why there is no token, when there is none.
    error: Option<String>,
    install_url: Option<String>,
}

impl Minted {
    /// [`UNLINKED`], for `error`.
    fn unlinked(error: String, install_url: Option<String>) -> Self {
        Self {
            value: zeroize::Zeroizing::new(UNLINKED.to_string()),
            expires_at_ms: None,
            error: Some(error),
            install_url,
        }
    }
}

impl RepoSync {
    /// Repository sync for this install's machines, minting with
    /// `tokens` (`None`: no App configured).
    #[must_use]
    pub fn new(
        provider: Arc<dyn VmProvider>,
        tokens: Option<Arc<dyn RepoTokens>>,
        install: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            tokens,
            install: install.into(),
            bindings: Bindings::default(),
            repos: Mutex::new(HashMap::new()),
            gates: Mutex::new(HashMap::new()),
        }
    }

    /// Keep pins across hub restarts and credential reconfiguration.
    #[must_use]
    pub fn with_binding_home(mut self, home: &Path) -> Self {
        self.bindings.dir = Some(
            home.join("repo-bindings")
                .join(blake3::hash(self.install.as_bytes()).to_hex().as_str()),
        );
        self
    }

    /// Look up the binding under its original placement key.
    ///
    /// # Errors
    /// When a stored pin is unreadable or invalid.
    pub async fn binding(&self, original: &RepoRef) -> CloudResult<Option<RepoBinding>> {
        self.bindings.get(original).await
    }

    /// Rotate the original secret after proving `candidate` is the
    /// repository pinned for `original`, and record it as its name.
    ///
    /// Without a pin (a binding from before pins were kept), only a
    /// `confirmed_id` the user typed can establish one: a name alone is
    /// never evidence of identity. With a pin, a `confirmed_id` that differs
    /// is refused.
    ///
    /// # Errors
    /// No pin and no confirmation, a candidate GitHub reports under another
    /// id or name, token delivery, or persistence.
    pub async fn refresh(
        &self,
        original: &RepoRef,
        candidate: &RepoRef,
        confirmed_id: Option<u64>,
    ) -> CloudResult<RepoBinding> {
        validate(candidate)?;
        let gate = self.gate(original);
        let _one = gate.lock().await;
        let previous = match (self.bindings.get(original).await?, confirmed_id) {
            (Some(pinned), Some(id)) if pinned.id != id => {
                return Err(refused(&"confirmed ID differs from the pinned repository"))
            }
            (Some(pinned), _) => pinned,
            (None, Some(id)) if id != 0 => RepoBinding {
                id,
                canonical: original.clone(),
                aliases: Vec::new(),
            },
            (None, _) => return Err(refused(&"no verified repository ID; confirm it first")),
        };
        let tokens = self
            .tokens
            .as_ref()
            .ok_or_else(|| refused(&NOT_CONFIGURED))?;
        // The grant is scoped by id; GitHub names the repository it scoped
        // it to, which must be the candidate.
        let token = tokens
            .mint_id(candidate, previous.id)
            .await
            .map_err(|e| refused(&e))?;
        if token.repository_id != previous.id {
            return Err(refused(&"token scope differs from pinned repository"));
        }
        let binding = previous.renamed(token.canonical);
        self.bindings.save(original, &binding, false).await?;
        self.set(original, &token.token, Some(token.expires_at_ms))
            .await?;
        self.note(original, None, None, true);
        Ok(binding)
    }

    /// Whether a GitHub App is configured here.
    #[must_use]
    pub fn configured(&self) -> bool {
        self.tokens.is_some()
    }

    /// The secret name of `repo`.
    #[must_use]
    pub fn secret_name(&self, repo: &RepoRef) -> String {
        names::repo_secret(&self.install, &repo.full_name())
    }

    /// The App's bot, for a machine's git identity; `None` without an
    /// App or when GitHub can't be asked.
    pub async fn identity(&self) -> Option<BotIdentity> {
        match self.tokens.as_ref()?.identity().await {
            Ok(identity) => Some(identity),
            Err(err) => {
                tracing::warn!(error = %err, "could not look up the GitHub App's bot");
                None
            }
        }
    }

    /// Make sure `repo`'s secret exists and holds a current value, before
    /// a machine names it. A repository the App can't reach still gets
    /// its secret (holding [`UNLINKED`]); the status says why.
    ///
    /// # Errors
    ///
    /// When boxd refuses the secret.
    pub async fn ensure(&self, repo: &RepoRef) -> CloudResult<RepoStatus> {
        self.sync(repo, true).await?;
        Ok(self.status(repo).unwrap_or_else(|| RepoStatus {
            repo: repo.clone(),
            secret: self.secret_name(repo),
            linked: false,
            expires_at_ms: None,
            synced_ms: None,
            error: None,
            install_url: None,
        }))
    }

    /// Re-mint every listed repository's token that expires within
    /// [`REPO_MARGIN_SECS`]. Repositories that failed recently are
    /// skipped until their backoff ends.
    pub async fn tick(&self, repos: &[RepoRef]) {
        for repo in repos {
            let waiting = self
                .repos
                .lock()
                .get(repo)
                .and_then(|state| state.retry_at)
                .is_some_and(|at| Instant::now() < at);
            if waiting {
                continue;
            }
            if let Err(err) = self.sync(repo, false).await {
                tracing::warn!(%repo, error = %err, "repo secret sync failed; backing off");
            }
        }
    }

    /// `repo`'s state, once it has been synced.
    #[must_use]
    pub fn status(&self, repo: &RepoRef) -> Option<RepoStatus> {
        let repos = self.repos.lock();
        let state = repos.get(repo)?;
        Some(RepoStatus {
            repo: repo.clone(),
            secret: self.secret_name(repo),
            linked: state.hash.is_some_and(|h| h != hash(UNLINKED)),
            expires_at_ms: state.expires_at_ms,
            synced_ms: state.synced_ms,
            error: state.error.clone(),
            install_url: state.install_url.clone(),
        })
    }

    fn gate(&self, repo: &RepoRef) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(self.gates.lock().entry(repo.clone()).or_default())
    }

    /// Whether `repo`'s secret holds a token good for longer than the
    /// margin.
    fn fresh(&self, repo: &RepoRef) -> bool {
        let margin_ms = u64::try_from(REPO_MARGIN_SECS).unwrap_or(0) * 1000;
        self.repos.lock().get(repo).is_some_and(|state| {
            state.hash.is_some_and(|h| h != hash(UNLINKED))
                && state
                    .expires_at_ms
                    .is_some_and(|at| at > now_ms().saturating_add(margin_ms))
        })
    }

    async fn sync(&self, repo: &RepoRef, strict: bool) -> CloudResult<()> {
        let gate = self.gate(repo);
        let _one = gate.lock().await;
        if self.fresh(repo) {
            return Ok(());
        }
        let Some(tokens) = self.tokens.as_ref() else {
            self.set(repo, UNLINKED, None).await.inspect_err(|err| {
                self.fail(repo, err.to_string(), None);
            })?;
            self.note(repo, Some(NOT_CONFIGURED.to_string()), None, false);
            return Ok(());
        };
        let Some(Minted {
            value,
            expires_at_ms,
            error,
            install_url,
        }) = self.mint(tokens.as_ref(), repo).await?
        else {
            return Ok(());
        };
        if let Err(err) = self.set(repo, &value, expires_at_ms).await {
            self.fail(repo, err.to_string(), install_url);
            if strict {
                return Err(err);
            }
            return Ok(());
        }
        let linked = error.is_none();
        self.note(repo, error, install_url, linked);
        Ok(())
    }

    /// Mint `repo`'s token with `tokens`: what its secret is set to, or
    /// `None` to keep what it holds (the mint failed, and the secret was
    /// set before).
    async fn mint(&self, tokens: &dyn RepoTokens, repo: &RepoRef) -> CloudResult<Option<Minted>> {
        let pinned = self.bindings.get(repo).await?;
        let result = match &pinned {
            Some(binding) => tokens.mint_id(&binding.canonical, binding.id).await,
            None => tokens.mint(repo).await,
        };
        Ok(match result {
            Ok(token) => {
                self.pin_grant(repo, pinned.as_ref(), &token).await?;
                Some(Minted {
                    value: token.token,
                    expires_at_ms: Some(token.expires_at_ms),
                    error: None,
                    install_url: None,
                })
            }
            Err(err @ GithubError::NotInstalled { .. }) => {
                let install_url = match &err {
                    GithubError::NotInstalled { install_url, .. } => install_url.clone(),
                    _ => None,
                };
                Some(Minted::unlinked(err.to_string(), install_url))
            }
            Err(err) => {
                // Keep whatever the secret holds; a token that is still
                // valid there keeps working.
                let known = self
                    .repos
                    .lock()
                    .get(repo)
                    .is_some_and(|s| s.hash.is_some());
                self.fail(repo, err.to_string(), None);
                (!known).then(|| Minted::unlinked(err.to_string(), None))
            }
        })
    }

    /// Check `token`'s grant against `repo`'s pin, or pin it: the first
    /// grant for a repository fixes its id for good.
    async fn pin_grant(
        &self,
        repo: &RepoRef,
        pinned: Option<&RepoBinding>,
        token: &RepoToken,
    ) -> CloudResult<()> {
        match pinned {
            Some(binding) if binding.id != token.repository_id => {
                Err(refused(&"token scope differs from pinned repository"))
            }
            Some(_) => Ok(()),
            None => {
                let binding = RepoBinding {
                    id: token.repository_id,
                    canonical: token.canonical.clone(),
                    aliases: Vec::new(),
                };
                self.bindings.save(repo, &binding, true).await
            }
        }
    }

    /// Record how the last sync of `repo` went. A sync that gave no token
    /// backs off like a failure, so an uninstalled App is not asked
    /// about every tick.
    fn note(
        &self,
        repo: &RepoRef,
        error: Option<String>,
        install_url: Option<String>,
        linked: bool,
    ) {
        let mut repos = self.repos.lock();
        let state = repos.entry(repo.clone()).or_default();
        state.install_url = install_url;
        if linked {
            state.error = None;
            state.failures = 0;
            state.retry_at = None;
        } else {
            state.error = error;
            Self::back_off(state);
        }
    }

    fn fail(&self, repo: &RepoRef, error: String, install_url: Option<String>) {
        let mut repos = self.repos.lock();
        let state = repos.entry(repo.clone()).or_default();
        state.error = Some(error);
        if install_url.is_some() {
            state.install_url = install_url;
        }
        Self::back_off(state);
    }

    fn back_off(state: &mut RepoState) {
        state.failures = state.failures.saturating_add(1);
        let backoff = Duration::from_secs(30)
            .saturating_mul(1 << state.failures.min(6))
            .min(MAX_BACKOFF);
        state.retry_at = Some(Instant::now() + backoff);
    }

    /// Set `repo`'s secret to `value` unless it already holds it.
    async fn set(
        &self,
        repo: &RepoRef,
        value: &str,
        expires_at_ms: Option<u64>,
    ) -> CloudResult<()> {
        let digest = hash(value);
        let unchanged = self
            .repos
            .lock()
            .get(repo)
            .and_then(|s| s.hash)
            .is_some_and(|h| h == digest);
        if !unchanged {
            self.provider
                .set_secret(&HostSecret {
                    name: self.secret_name(repo),
                    value: zeroize::Zeroizing::new(value.to_string()),
                    domains: REPO_HOSTS.iter().map(|host| (*host).to_string()).collect(),
                    replace_in: vec!["headers".to_string()],
                })
                .await?;
            tracing::info!(%repo, linked = value != UNLINKED, "repo secret set");
        }
        let mut repos = self.repos.lock();
        let state = repos.entry(repo.clone()).or_default();
        if !unchanged {
            state.hash = Some(digest);
            state.synced_ms = Some(now_ms());
        }
        state.expires_at_ms = expires_at_ms;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
