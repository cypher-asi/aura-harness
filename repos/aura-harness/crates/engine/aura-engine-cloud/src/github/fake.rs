//! [`FakeRepoTokens`]: repository tokens in memory, for tests.

use std::collections::HashMap;

use async_trait::async_trait;
use parking_lot::Mutex;
use zeroize::Zeroizing;

use super::{BotIdentity, GithubError, RepoIdentity, RepoRef, RepoToken, RepoTokens};

/// What [`FakeRepoTokens`] mints for a repo: a token and when it expires.
type FakeMint = Result<(String, u64), GithubError>;

/// [`RepoTokens`] in memory, for tests.
#[derive(Debug)]
pub struct FakeRepoTokens {
    identity: BotIdentity,
    ids: Mutex<HashMap<RepoRef, u64>>,
    tokens: Mutex<HashMap<RepoRef, FakeMint>>,
    mints: Mutex<Vec<RepoRef>>,
    /// Old names GitHub redirects to the name they became
    renamed: Mutex<HashMap<RepoRef, RepoRef>>,
}

impl FakeRepoTokens {
    /// An App with slug `slug`, installed nowhere yet.
    #[must_use]
    pub fn new(slug: &str) -> Self {
        Self {
            identity: BotIdentity {
                slug: slug.to_string(),
                account_id: Some(41_000_000),
            },
            ids: Mutex::default(),
            tokens: Mutex::new(HashMap::new()),
            mints: Mutex::new(Vec::new()),
            renamed: Mutex::default(),
        }
    }

    /// `from` was renamed to `to`: GitHub serves `to` at `from`, and the
    /// App no longer mints for `from` by name.
    pub fn rename(&self, from: &RepoRef, to: &RepoRef) {
        self.renamed.lock().insert(from.clone(), to.clone());
        self.tokens.lock().remove(from);
    }

    /// From now on, minting for `repo` gives `token`, expiring at
    /// `expires_at_ms`.
    pub fn install(&self, repo: &RepoRef, token: &str, expires_at_ms: u64) {
        {
            let mut ids = self.ids.lock();
            let next = ids.values().max().copied().unwrap_or_default() + 1;
            ids.entry(repo.clone()).or_insert(next);
        }
        self.tokens
            .lock()
            .insert(repo.clone(), Ok((token.to_string(), expires_at_ms)));
    }

    /// Serve an explicit repository ID (e.g. the same repository at a new name).
    pub fn install_id(&self, repo: &RepoRef, id: u64, token: &str, expires_at_ms: u64) {
        self.ids.lock().insert(repo.clone(), id);
        self.install(repo, token, expires_at_ms);
    }

    /// From now on, minting for `repo` fails with `err`.
    pub fn fail(&self, repo: &RepoRef, err: GithubError) {
        self.tokens.lock().insert(repo.clone(), Err(err));
    }

    /// How often a token for `repo` was asked for.
    #[must_use]
    pub fn mints(&self, repo: &RepoRef) -> usize {
        self.mints.lock().iter().filter(|r| *r == repo).count()
    }
}

#[async_trait]
impl RepoTokens for FakeRepoTokens {
    async fn identity(&self) -> Result<BotIdentity, GithubError> {
        Ok(self.identity.clone())
    }

    async fn mint(&self, repo: &RepoRef) -> Result<RepoToken, GithubError> {
        self.mints.lock().push(repo.clone());
        match self.tokens.lock().get(repo).cloned() {
            Some(Ok((token, expires_at_ms))) => Ok(RepoToken {
                repository_id: self.ids.lock()[repo],
                canonical: repo.clone(),
                token: Zeroizing::new(token),
                expires_at_ms,
            }),
            Some(Err(err)) => Err(err),
            None => Err(GithubError::NotInstalled {
                repo: repo.full_name(),
                install_url: Some(self.identity.install_url()),
            }),
        }
    }

    async fn mint_id(&self, repo: &RepoRef, id: u64) -> Result<RepoToken, GithubError> {
        let token = self.mint(repo).await?;
        if token.repository_id != id {
            return Err(GithubError::NotInstalled {
                repo: repo.full_name(),
                install_url: Some(self.identity.install_url()),
            });
        }
        Ok(token)
    }

    /// The repository at `repo`, following a rename. Like a public
    /// repository, any repository the fake knows is readable.
    async fn identify(
        &self,
        repo: &RepoRef,
        _via: &RepoToken,
    ) -> Result<RepoIdentity, GithubError> {
        let canonical = self
            .renamed
            .lock()
            .get(repo)
            .cloned()
            .unwrap_or_else(|| repo.clone());
        let id = self.ids.lock().get(&canonical).copied();
        id.map(|id| RepoIdentity { id, canonical })
            .ok_or(GithubError::Api {
                op: "repository lookup",
                status: 404,
                message: "Not Found".into(),
            })
    }
}
