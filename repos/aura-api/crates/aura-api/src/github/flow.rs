//! Minting a one-repository token for a linked user, and protecting a
//! branch so only the merge queue lands on it.
//!
//! Every mint is checked live: the minted token asks GitHub for the
//! linked account's access to the repository, and a token whose account
//! isn't the linked user id, or lacks the access, is revoked before the
//! refusal is answered.

use super::api::{GhToken, GithubError, Installation, MintAsk, Minted, RepoName, RepoTarget};
use super::links::GithubLink;
use super::{GithubService, GITHUB_WEB};
use aura_hub_client::github::{
    MintedToken, ProtectAsk, Protection, TokenAccess, TokenAsk, QUEUE_STATUS_CONTEXT, RULESET_NAME,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What a land token asks for besides a member's, each dropped when the
/// installation wasn't granted it.
const OPTIONAL: [&str; 2] = ["workflows", "statuses"];

/// Why a token or a protection was refused.
#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    /// The ask isn't well formed.
    #[error("{0}")]
    Invalid(String),
    /// The caller hasn't linked a GitHub account.
    #[error("connect your GitHub account first: /github connect")]
    NotConnected,
    /// The App isn't installed on the repository.
    #[error("the Aura app is not installed on {repo}; install it at {install_url}")]
    NotInstalled { repo: String, install_url: String },
    /// The linked account lacks the access.
    #[error("{0}")]
    NoAccess(String),
    /// Aura can't do it; the user takes this one step.
    #[error("{message}")]
    ManualStep { message: String, url: String },
    /// GitHub refused or failed.
    #[error(transparent)]
    Github(#[from] GithubError),
}

/// The permissions a token for `access` asks for.
#[must_use]
pub fn permissions_for(access: TokenAccess) -> BTreeMap<String, String> {
    let pairs: &[(&str, &str)] = match access {
        TokenAccess::Member => &[("contents", "write"), ("pull_requests", "write")],
        TokenAccess::Land => &[
            ("contents", "write"),
            ("pull_requests", "write"),
            ("workflows", "write"),
            ("statuses", "write"),
        ],
        TokenAccess::Read => &[("contents", "read")],
    };
    pairs
        .iter()
        .map(|(name, level)| ((*name).to_string(), (*level).to_string()))
        .collect()
}

/// Whether `role` gives what `access` needs: push for member and land,
/// anything but `none` for read.
#[must_use]
pub fn role_allows(role: &str, access: TokenAccess) -> bool {
    match access {
        TokenAccess::Read => !role.is_empty() && role != "none",
        TokenAccess::Member | TokenAccess::Land => matches!(role, "admin" | "maintain" | "write"),
    }
}

/// The ruleset `protect` keeps on `branch`: the queue's status required
/// from App `app_id`, no force pushes, no deletion, nobody bypassing.
#[must_use]
pub fn ruleset_body(branch: &str, app_id: u64) -> Value {
    json!({
        "name": RULESET_NAME,
        "target": "branch",
        "enforcement": "active",
        "conditions": {
            "ref_name": { "include": [format!("refs/heads/{branch}")], "exclude": [] }
        },
        "bypass_actors": [],
        "rules": [
            { "type": "deletion" },
            { "type": "non_fast_forward" },
            {
                "type": "required_status_checks",
                "parameters": {
                    "strict_required_status_checks_policy": false,
                    "do_not_enforce_on_create": false,
                    "required_status_checks": [
                        { "context": QUEUE_STATUS_CONTEXT, "integration_id": app_id }
                    ]
                }
            }
        ]
    })
}

/// Whether `branch` is a plain branch name: 1 to 200 of letters, digits
/// and `-._/`, no `..` or `//`, not starting with `-`, `.` or `/`, not
/// ending with `/`, `.` or `.lock`.
#[must_use]
pub fn plain_branch(branch: &str) -> bool {
    (1..=200).contains(&branch.len())
        && branch
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'/'))
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.starts_with(['-', '.', '/'])
        && !branch.ends_with(['/', '.'])
        && !branch.ends_with(".lock")
}

/// `repo` parsed, or [`Refusal::Invalid`].
///
/// # Errors
/// [`Refusal::Invalid`] for anything but a plain `owner/name`.
pub fn repo_name(repo: &str) -> Result<RepoName, Refusal> {
    RepoName::parse(repo.trim())
        .ok_or_else(|| Refusal::Invalid("repo must be a plain owner/name".to_string()))
}

pub(crate) const PROJECT: &str = "cypher-asi/aura-harness";
pub(crate) const PROJECT_ID: u64 = 1_127_937_869;

impl GithubService {
    /// A token for `ask` as the user `link` names.
    ///
    /// # Errors
    /// [`Refusal`].
    pub async fn token(&self, link: &GithubLink, ask: &TokenAsk) -> Result<MintedToken, Refusal> {
        let repo = repo_name(&ask.repo)?;
        let installation = self.installation(&repo).await?;
        let target = ask
            .repository_id
            .map_or_else(|| RepoTarget::Name(repo.name.clone()), RepoTarget::Id);
        let minted = self
            .mint_dropping(&installation, target, permissions_for(ask.access))
            .await?;
        let role = match self.live_role(&minted.token, &repo, link).await {
            Ok(role) => role,
            Err(error) => {
                self.revoke_quietly(&minted.token).await;
                return Err(error.into());
            }
        };
        if !role
            .as_deref()
            .is_some_and(|role| role_allows(role, ask.access))
        {
            self.revoke_quietly(&minted.token).await;
            return Err(Refusal::NoAccess(format!(
                "GitHub @{} can't {} {} now",
                link.login,
                if ask.access == TokenAccess::Read {
                    "read"
                } else {
                    "push to"
                },
                repo.full()
            )));
        }
        let writes = |name: &str| minted.permissions.get(name).map(String::as_str) == Some("write");
        let (workflows, statuses) = (writes("workflows"), writes("statuses"));
        tracing::info!(
            repo = %minted.full_name, access = ?ask.access, workflows, statuses,
            "GitHub token minted"
        );
        Ok(MintedToken {
            token: minted.token.expose().to_string(),
            expires_at_ms: minted.expires_at_ms,
            repository_id: minted.repository_id,
            full_name: minted.full_name,
            workflows,
            statuses,
        })
    }

    /// Protect `ask.branch` of `ask.repo` with the queue's ruleset, as the
    /// user `link` names, who must be the repository's admin.
    ///
    /// # Errors
    /// [`Refusal`]; [`Refusal::ManualStep`] when the installation can't
    /// manage rulesets or statuses.
    pub async fn protect(
        &self,
        link: &GithubLink,
        ask: &ProtectAsk,
    ) -> Result<Protection, Refusal> {
        let repo = repo_name(&ask.repo)?;
        if !plain_branch(&ask.branch) {
            return Err(Refusal::Invalid(
                "branch is not a plain branch name".to_string(),
            ));
        }
        let installation = self.installation(&repo).await?;
        let reader = self
            .mint_dropping(
                &installation,
                RepoTarget::Name(repo.name.clone()),
                permissions_for(TokenAccess::Read),
            )
            .await?;
        let role = self.live_role(&reader.token, &repo, link).await;
        self.revoke_quietly(&reader.token).await;
        if role?.as_deref() != Some("admin") {
            return Err(Refusal::NoAccess(format!(
                "GitHub @{} is not an admin of {}",
                link.login,
                repo.full()
            )));
        }
        if !(installation.writes("administration") && installation.writes("statuses")) {
            return Err(manual_step(&installation, &repo, &ask.branch));
        }
        let admin = self
            .api
            .mint(&MintAsk {
                installation_id: installation.id,
                repository: RepoTarget::Name(repo.name.clone()),
                permissions: [("administration".to_string(), "write".to_string())].into(),
            })
            .await?;
        let kept = self.keep_ruleset(&admin.token, &repo, &ask.branch).await;
        self.revoke_quietly(&admin.token).await;
        let (ruleset_id, created) = kept?;
        tracing::info!(repo = %repo.full(), branch = %ask.branch, ruleset_id, created, "branch protected");
        Ok(Protection {
            ruleset_id,
            url: format!("{GITHUB_WEB}/{}/rules/{ruleset_id}", repo.full()),
            created,
        })
    }

    /// Create the queue's ruleset on `repo`, or update the one of its
    /// name: its id, and whether it was made now.
    async fn keep_ruleset(
        &self,
        token: &GhToken,
        repo: &RepoName,
        branch: &str,
    ) -> Result<(u64, bool), GithubError> {
        let body = ruleset_body(branch, self.app_id);
        let existing = self.api.rulesets(token, repo).await?;
        match existing.iter().find(|ruleset| ruleset.name == RULESET_NAME) {
            Some(ruleset) => {
                self.api
                    .update_ruleset(token, repo, ruleset.id, &body)
                    .await?;
                Ok((ruleset.id, false))
            }
            None => Ok((self.api.create_ruleset(token, repo, &body).await?, true)),
        }
    }

    /// The App's installation on `repo`, or [`Refusal::NotInstalled`]
    /// with where to install it.
    async fn installation(&self, repo: &RepoName) -> Result<Installation, Refusal> {
        match self.api.repo_installation(repo).await? {
            Some(installation) => Ok(installation),
            None => {
                let app = self.api.app().await?;
                Err(Refusal::NotInstalled {
                    repo: repo.full(),
                    install_url: Self::install_url(&app.slug, None),
                })
            }
        }
    }

    /// Mint `permissions`; when GitHub says some aren't granted (422),
    /// drop the optional ones the installation lacks and try once more.
    async fn mint_dropping(
        &self,
        installation: &Installation,
        repository: RepoTarget,
        permissions: BTreeMap<String, String>,
    ) -> Result<Minted, GithubError> {
        let mut ask = MintAsk {
            installation_id: installation.id,
            repository,
            permissions,
        };
        match self.api.mint(&ask).await {
            Err(error) if error.is_status(422) => {
                let before = ask.permissions.len();
                ask.permissions.retain(|name, _| {
                    !OPTIONAL.contains(&name.as_str()) || installation.writes(name)
                });
                if ask.permissions.len() == before {
                    return Err(error);
                }
                tracing::info!(
                    installation = installation.id,
                    kept = ?ask.permissions.keys().collect::<Vec<_>>(),
                    "the installation lacks some permissions; minting without them"
                );
                self.api.mint(&ask).await
            }
            other => other,
        }
    }

    /// Shared project compute is for current writers only. The metadata
    /// probe is never attached to an agent or returned to the device.
    pub(crate) async fn project_writer(&self, link: &GithubLink) -> Result<bool, Refusal> {
        let repo = repo_name(PROJECT)?;
        let installation = self.installation(&repo).await?;
        let id = PROJECT_ID;
        let minted = self
            .mint_dropping(
                &installation,
                RepoTarget::Id(id),
                permissions_for(TokenAccess::Read),
            )
            .await?;
        let role = self.live_role(&minted.token, &repo, link).await;
        self.revoke_quietly(&minted.token).await;
        Ok(minted.repository_id == id
            && minted.full_name == repo.full()
            && role?.is_some_and(|r| role_allows(&r, TokenAccess::Member)))
    }

    /// Mint only for the enrolled project. Check the returned permissions, not
    /// only the requested permissions; GitHub may include implicit metadata read.
    pub(crate) async fn recovery_token(
        &self,
        link: &GithubLink,
        access: TokenAccess,
    ) -> Result<Minted, Refusal> {
        if access == TokenAccess::Land || !self.project_writer(link).await? {
            return Err(Refusal::NoAccess("not a project writer".into()));
        }
        let repo = repo_name(PROJECT)?;
        let install = self.installation(&repo).await?;
        let mut expected = permissions_for(access);
        expected.retain(|name, _| name == "contents");
        let minted = self
            .mint_dropping(&install, RepoTarget::Id(PROJECT_ID), expected.clone())
            .await?;
        let writer = self.live_role(&minted.token, &repo, link).await;
        if !matches!(writer, Ok(Some(ref role)) if role_allows(role, TokenAccess::Member))
            || minted.repository_id != PROJECT_ID
            || minted.full_name != PROJECT
            || !expected
                .iter()
                .all(|(k, v)| minted.permissions.get(k) == Some(v))
            || !minted
                .permissions
                .iter()
                .all(|(k, v)| expected.get(k) == Some(v) || (k == "metadata" && v == "read"))
        {
            self.revoke_quietly(&minted.token).await;
            return Err(Refusal::NoAccess("unexpected recovery grant".into()));
        }
        Ok(minted)
    }

    /// The linked user's role on `repo` as `token` reads it; `None` when
    /// GitHub knows them there under another user id, or not at all.
    async fn live_role(
        &self,
        token: &GhToken,
        repo: &RepoName,
        link: &GithubLink,
    ) -> Result<Option<String>, GithubError> {
        let collaborator = self.api.collaborator(token, repo, &link.login).await?;
        Ok(collaborator
            .filter(|c| c.user_id == link.github_user_id)
            .map(|c| c.role))
    }

    /// Revoke `token`; a failure is logged, as the token expires anyway.
    pub(crate) async fn revoke_quietly(&self, token: &GhToken) {
        if let Err(error) = self.api.revoke(token).await {
            tracing::warn!(%error, "a GitHub token could not be revoked; it expires within the hour");
        }
    }
}

/// The one step a user takes when the installation can't protect the
/// branch itself.
fn manual_step(installation: &Installation, repo: &RepoName, branch: &str) -> Refusal {
    let url = format!("{GITHUB_WEB}/{}/settings/rules", repo.full());
    Refusal::ManualStep {
        message: format!(
            "Accept the Aura app's Administration and Commit statuses permissions on {}, \
             or add a ruleset for {branch} at {url}: require status check \
             {QUEUE_STATUS_CONTEXT} from the Aura app, block force pushes, restrict deletions",
            installation.account
        ),
        url,
    }
}

#[cfg(test)]
mod tests;
