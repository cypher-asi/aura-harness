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
    /// Read-only mints, apart from `mints`.
    read_mints: Mutex<Vec<RepoRef>>,
    /// The merge queue runner's mints, apart from `mints`.
    land_mints: Mutex<Vec<RepoRef>>,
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
            read_mints: Mutex::new(Vec::new()),
            land_mints: Mutex::new(Vec::new()),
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

    /// How often a read-only token for `repo` was asked for.
    #[must_use]
    pub fn read_mints(&self, repo: &RepoRef) -> usize {
        self.read_mints.lock().iter().filter(|r| *r == repo).count()
    }

    /// How often the merge queue runner's token for `repo` was asked for.
    #[must_use]
    pub fn land_mints(&self, repo: &RepoRef) -> usize {
        self.land_mints.lock().iter().filter(|r| *r == repo).count()
    }

    /// What minting for `repo` gives, restricted to `id` when given.
    fn grant(&self, repo: &RepoRef, id: Option<u64>) -> Result<RepoToken, GithubError> {
        let not_installed = || GithubError::NotInstalled {
            repo: repo.full_name(),
            install_url: Some(self.identity.install_url()),
        };
        let Some((token, expires_at_ms)) = self.tokens.lock().get(repo).cloned().transpose()?
        else {
            return Err(not_installed());
        };
        let repository_id = self
            .ids
            .lock()
            .get(repo)
            .copied()
            .ok_or_else(not_installed)?;
        if id.is_some_and(|id| id != repository_id) {
            return Err(not_installed());
        }
        Ok(RepoToken {
            repository_id,
            canonical: repo.clone(),
            token: Zeroizing::new(token),
            expires_at_ms,
        })
    }
}

#[async_trait]
impl RepoTokens for FakeRepoTokens {
    async fn identity(&self) -> Result<BotIdentity, GithubError> {
        Ok(self.identity.clone())
    }

    async fn mint(&self, repo: &RepoRef) -> Result<RepoToken, GithubError> {
        self.mints.lock().push(repo.clone());
        self.grant(repo, None)
    }

    async fn mint_id(&self, repo: &RepoRef, id: u64) -> Result<RepoToken, GithubError> {
        self.mints.lock().push(repo.clone());
        self.grant(repo, Some(id))
    }

    /// As [`Self::mint`], counted apart, with the token `read:<token>`.
    async fn mint_read(&self, repo: &RepoRef, id: Option<u64>) -> Result<RepoToken, GithubError> {
        self.read_mints.lock().push(repo.clone());
        let mut token = self.grant(repo, id)?;
        token.token = Zeroizing::new(format!("read:{}", token.token.as_str()));
        Ok(token)
    }

    /// As [`Self::mint`], counted apart, with the token `land:<token>`.
    async fn mint_land(&self, repo: &RepoRef, id: Option<u64>) -> Result<RepoToken, GithubError> {
        self.land_mints.lock().push(repo.clone());
        let mut token = self.grant(repo, id)?;
        token.token = Zeroizing::new(format!("land:{}", token.token.as_str()));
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
