//! [`FakeGithub`]: GitHub in memory, for tests. It knows OAuth codes and
//! the users they are for, the App's installations and what each was
//! granted, people's roles on repositories, the tokens it minted and
//! revoked, and rulesets; it records every call.
//!
//! Like GitHub, minting refuses (422) a permission the installation
//! wasn't granted, and an installation token works until it is revoked.

use super::api::{
    Collaborator, GhToken, GithubApi, GithubError, GithubUser, Installation, MintAsk, Minted,
    RepoAccess, RepoName, RepoTarget, RulesetRef, UserInstallation,
};
use async_trait::async_trait;
use aura_hub_client::github::AppView;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The 422 message GitHub gives for a permission the installation lacks.
pub const NOT_GRANTED: &str = "The permissions requested are not granted to this installation.";

/// A repository the fake knows.
#[derive(Debug, Clone)]
pub struct FakeRepo {
    pub id: u64,
    pub full_name: String,
    pub installation_id: u64,
}

/// A ruleset the fake keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct FakeRuleset {
    pub id: u64,
    pub repo: String,
    pub body: Value,
}

/// What the fake holds.
#[derive(Debug)]
pub struct FakeState {
    pub app: AppView,
    /// OAuth code to the user token it exchanges for.
    pub codes: BTreeMap<String, String>,
    /// User token to its user.
    pub users: BTreeMap<String, GithubUser>,
    /// User token to the installations it sees.
    pub user_installations: BTreeMap<String, Vec<u64>>,
    /// Installations by id.
    pub installations: BTreeMap<u64, Installation>,
    /// Repositories by `owner/name`, lowercase.
    pub repos: BTreeMap<String, FakeRepo>,
    /// `(owner/name, login)`, lowercase, to their role and user id.
    pub roles: BTreeMap<(String, String), Collaborator>,
    /// Every mint asked for, refused or not.
    pub mints: Vec<MintAsk>,
    /// Live installation tokens to what they were granted.
    pub tokens: BTreeMap<String, BTreeMap<String, String>>,
    /// Tokens revoked, in order.
    pub revoked: Vec<String>,
    pub rulesets: Vec<FakeRuleset>,
    /// Every call, as its name.
    pub calls: Vec<String>,
    next: u64,
}

impl Default for FakeState {
    fn default() -> Self {
        Self {
            app: AppView {
                slug: "aura-test".to_string(),
                bot_id: Some(99),
                app_id: Some(4242),
            },
            codes: BTreeMap::new(),
            users: BTreeMap::new(),
            user_installations: BTreeMap::new(),
            installations: BTreeMap::new(),
            repos: BTreeMap::new(),
            roles: BTreeMap::new(),
            mints: Vec::new(),
            tokens: BTreeMap::new(),
            revoked: Vec::new(),
            rulesets: Vec::new(),
            calls: Vec::new(),
            next: 1000,
        }
    }
}

/// GitHub in memory.
#[derive(Clone, Default)]
pub struct FakeGithub {
    state: Arc<Mutex<FakeState>>,
}

impl FakeGithub {
    /// What it holds.
    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// OAuth `code` signs in GitHub user `id` (`login`), whose token sees
    /// `installations`.
    pub fn add_user(&self, code: &str, id: u64, login: &str, installations: &[u64]) {
        let token = format!("gho_{login}");
        let mut state = self.state();
        state.codes.insert(code.to_string(), token.clone());
        let user = GithubUser {
            id,
            login: login.to_string(),
        };
        state.users.insert(token.clone(), user);
        state
            .user_installations
            .insert(token, installations.to_vec());
    }

    /// Installation `id` on `account`, granted `permissions`
    /// (`(name, level)`), reaching `repos` (`(id, owner/name)`).
    pub fn install(
        &self,
        id: u64,
        account: &str,
        permissions: &[(&str, &str)],
        repos: &[(u64, &str)],
    ) {
        let mut state = self.state();
        let permissions = permissions
            .iter()
            .map(|(name, level)| ((*name).to_string(), (*level).to_string()))
            .collect();
        state.installations.insert(
            id,
            Installation {
                id,
                account: account.to_string(),
                permissions,
            },
        );
        for (repo_id, full_name) in repos {
            state.repos.insert(
                full_name.to_ascii_lowercase(),
                FakeRepo {
                    id: *repo_id,
                    full_name: (*full_name).to_string(),
                    installation_id: id,
                },
            );
        }
    }

    /// GitHub user `user_id` (`login`) has `role` on `repo`.
    pub fn set_role(&self, repo: &str, login: &str, user_id: u64, role: &str) {
        let key = (repo.to_ascii_lowercase(), login.to_ascii_lowercase());
        let collaborator = Collaborator {
            user_id,
            role: role.to_string(),
        };
        self.state().roles.insert(key, collaborator);
    }

    /// The calls made, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.state().calls.clone()
    }

    fn record(&self, call: &str) -> MutexGuard<'_, FakeState> {
        let mut state = self.state();
        state.calls.push(call.to_string());
        state
    }
}

fn refused(call: &'static str, status: u16, message: &str) -> GithubError {
    GithubError::Refused {
        call,
        status,
        message: message.to_string(),
    }
}

impl FakeState {
    /// The user of a user token.
    fn user_of(&self, call: &'static str, token: &GhToken) -> Result<GithubUser, GithubError> {
        self.users
            .get(token.expose())
            .cloned()
            .ok_or_else(|| refused(call, 401, "Bad credentials"))
    }

    /// What a live installation token was granted.
    fn grants_of(
        &self,
        call: &'static str,
        token: &GhToken,
    ) -> Result<BTreeMap<String, String>, GithubError> {
        self.tokens
            .get(token.expose())
            .cloned()
            .ok_or_else(|| refused(call, 401, "Bad credentials"))
    }

    fn repo_of_target(&self, installation_id: u64, target: &RepoTarget) -> Option<FakeRepo> {
        self.repos
            .values()
            .find(|repo| {
                repo.installation_id == installation_id
                    && match target {
                        RepoTarget::Name(name) => repo
                            .full_name
                            .split_once('/')
                            .is_some_and(|(_, n)| n.eq_ignore_ascii_case(name)),
                        RepoTarget::Id(id) => repo.id == *id,
                    }
            })
            .cloned()
    }
}

/// Whether `granted` covers `asked`: `write` covers `read`.
fn covers(granted: &BTreeMap<String, String>, name: &str, asked: &str) -> bool {
    match granted.get(name).map(String::as_str) {
        Some("write") => true,
        Some("read") => asked == "read",
        _ => false,
    }
}

#[async_trait]
impl GithubApi for FakeGithub {
    async fn app(&self) -> Result<AppView, GithubError> {
        Ok(self.record("app").app.clone())
    }

    async fn exchange_code(&self, code: &str) -> Result<GhToken, GithubError> {
        let state = self.record("exchange_code");
        state.codes.get(code).map(GhToken::new).ok_or_else(|| {
            refused(
                "exchange_code",
                200,
                "The code passed is incorrect or expired.",
            )
        })
    }

    async fn user(&self, token: &GhToken) -> Result<GithubUser, GithubError> {
        self.record("user").user_of("user", token)
    }

    async fn user_installations(
        &self,
        token: &GhToken,
    ) -> Result<Vec<UserInstallation>, GithubError> {
        let state = self.record("user_installations");
        state.user_of("user_installations", token)?;
        let ids = state
            .user_installations
            .get(token.expose())
            .cloned()
            .unwrap_or_default();
        Ok(ids
            .iter()
            .filter_map(|id| state.installations.get(id))
            .map(|installation| UserInstallation {
                id: installation.id,
                account: installation.account.clone(),
            })
            .collect())
    }

    async fn installation_repos(
        &self,
        token: &GhToken,
        installation_id: u64,
    ) -> Result<Vec<RepoAccess>, GithubError> {
        let state = self.record("installation_repos");
        let user = state.user_of("installation_repos", token)?;
        Ok(state
            .repos
            .values()
            .filter(|repo| repo.installation_id == installation_id)
            .map(|repo| {
                let key = (
                    repo.full_name.to_ascii_lowercase(),
                    user.login.to_ascii_lowercase(),
                );
                let role = state.roles.get(&key).map_or("read", |c| c.role.as_str());
                RepoAccess {
                    id: repo.id,
                    full_name: repo.full_name.clone(),
                    role: role.to_string(),
                }
            })
            .collect())
    }

    async fn repo_installation(
        &self,
        repo: &RepoName,
    ) -> Result<Option<Installation>, GithubError> {
        let state = self.record("repo_installation");
        Ok(state
            .repos
            .get(&repo.full().to_ascii_lowercase())
            .and_then(|repo| state.installations.get(&repo.installation_id))
            .cloned())
    }

    async fn mint(&self, ask: &MintAsk) -> Result<Minted, GithubError> {
        let call = "mint";
        let mut state = self.record(call);
        state.mints.push(ask.clone());
        let installation = state
            .installations
            .get(&ask.installation_id)
            .cloned()
            .ok_or_else(|| refused(call, 404, "Not Found"))?;
        if !ask
            .permissions
            .iter()
            .all(|(name, level)| covers(&installation.permissions, name, level))
        {
            return Err(refused(call, 422, NOT_GRANTED));
        }
        let repo = state
            .repo_of_target(ask.installation_id, &ask.repository)
            .ok_or_else(|| refused(call, 422, "There is at least one repository that does not exist or is not accessible to the parent installation."))?;
        state.next += 1;
        let token = format!("ghs_fake_{}", state.next);
        state.tokens.insert(token.clone(), ask.permissions.clone());
        Ok(Minted {
            token: GhToken::new(token),
            expires_at_ms: 4_102_444_800_000,
            repository_id: repo.id,
            full_name: repo.full_name,
            permissions: ask.permissions.clone(),
        })
    }

    async fn collaborator(
        &self,
        token: &GhToken,
        repo: &RepoName,
        login: &str,
    ) -> Result<Option<Collaborator>, GithubError> {
        let state = self.record("collaborator");
        state.grants_of("collaborator", token)?;
        let key = (repo.full().to_ascii_lowercase(), login.to_ascii_lowercase());
        Ok(state.roles.get(&key).cloned())
    }

    async fn revoke(&self, token: &GhToken) -> Result<(), GithubError> {
        let mut state = self.record("revoke");
        state.grants_of("revoke", token)?;
        state.tokens.remove(token.expose());
        state.revoked.push(token.expose().to_string());
        Ok(())
    }

    async fn rulesets(
        &self,
        token: &GhToken,
        repo: &RepoName,
    ) -> Result<Vec<RulesetRef>, GithubError> {
        let state = self.record("rulesets");
        let grants = state.grants_of("rulesets", token)?;
        if !covers(&grants, "administration", "read") {
            return Err(refused(
                "rulesets",
                403,
                "Resource not accessible by integration",
            ));
        }
        let full = repo.full().to_ascii_lowercase();
        Ok(state
            .rulesets
            .iter()
            .filter(|ruleset| ruleset.repo == full)
            .map(|ruleset| RulesetRef {
                id: ruleset.id,
                name: ruleset.body["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            })
            .collect())
    }

    async fn create_ruleset(
        &self,
        token: &GhToken,
        repo: &RepoName,
        body: &Value,
    ) -> Result<u64, GithubError> {
        let mut state = self.record("create_ruleset");
        let grants = state.grants_of("create_ruleset", token)?;
        if !covers(&grants, "administration", "write") {
            return Err(refused(
                "create_ruleset",
                403,
                "Resource not accessible by integration",
            ));
        }
        state.next += 1;
        let id = state.next;
        let ruleset = FakeRuleset {
            id,
            repo: repo.full().to_ascii_lowercase(),
            body: body.clone(),
        };
        state.rulesets.push(ruleset);
        Ok(id)
    }

    async fn update_ruleset(
        &self,
        token: &GhToken,
        repo: &RepoName,
        id: u64,
        body: &Value,
    ) -> Result<(), GithubError> {
        let mut state = self.record("update_ruleset");
        let grants = state.grants_of("update_ruleset", token)?;
        if !covers(&grants, "administration", "write") {
            return Err(refused(
                "update_ruleset",
                403,
                "Resource not accessible by integration",
            ));
        }
        let full = repo.full().to_ascii_lowercase();
        let ruleset = state
            .rulesets
            .iter_mut()
            .find(|ruleset| ruleset.id == id && ruleset.repo == full)
            .ok_or_else(|| refused("update_ruleset", 404, "Not Found"))?;
        ruleset.body = body.clone();
        Ok(())
    }
}
