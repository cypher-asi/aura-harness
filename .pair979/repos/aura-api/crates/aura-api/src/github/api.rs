//! [`GithubApi`]: the GitHub calls aura-api makes, as a trait so routes
//! are tested against [`super::FakeGithub`]; [`super::HttpGithub`] is the
//! real one.
//!
//! Tokens travel as [`GhToken`], which never prints. A [`GithubError`]
//! carries the call, the status and GitHub's own `message`, never a
//! token, key or body.

use async_trait::async_trait;
use aura_hub_client::github::AppView;
use serde_json::Value;
use std::collections::BTreeMap;

/// A GitHub token: a user's OAuth token or an installation token. Never
/// printed or logged; [`GhToken::expose`] gives it to the one call that
/// sends it.
#[derive(Clone, PartialEq, Eq)]
pub struct GhToken(String);

impl GhToken {
    /// Wrap `token`.
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// The token itself.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for GhToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GhToken([redacted])")
    }
}

/// A GitHub call that failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GithubError {
    /// GitHub couldn't be reached or didn't answer in time.
    #[error("{call}: {why}")]
    Transport {
        call: &'static str,
        why: &'static str,
    },
    /// GitHub answered with an error; `message` is GitHub's own.
    #[error("{call}: GitHub answered {status}: {message}")]
    Refused {
        call: &'static str,
        status: u16,
        message: String,
    },
    /// GitHub's answer isn't what the call expects.
    #[error("{call}: GitHub's answer could not be read")]
    Malformed { call: &'static str },
    /// The App's JWT couldn't be made.
    #[error("the App's JWT could not be made: {0}")]
    Key(&'static str),
}

impl GithubError {
    /// Whether GitHub answered `status`.
    #[must_use]
    pub fn is_status(&self, status: u16) -> bool {
        matches!(self, Self::Refused { status: s, .. } if *s == status)
    }
}

/// A repository's `owner/name`, checked to be plain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoName {
    pub owner: String,
    pub name: String,
}

impl RepoName {
    /// `owner/name` if both parts are plain: the owner 1 to 39 letters,
    /// digits and `-`, the name 1 to 100 letters, digits and `-._`, not
    /// `.` or `..`.
    #[must_use]
    pub fn parse(full: &str) -> Option<Self> {
        let (owner, name) = full.split_once('/')?;
        let owner_ok = (1..=39).contains(&owner.len())
            && owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let name_ok = (1..=100).contains(&name.len())
            && name != "."
            && name != ".."
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'));
        (owner_ok && name_ok).then(|| Self {
            owner: owner.to_string(),
            name: name.to_string(),
        })
    }

    /// `owner/name`.
    #[must_use]
    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// The GitHub user an OAuth token is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubUser {
    pub id: u64,
    pub login: String,
}

/// An installation of the App the user can see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserInstallation {
    pub id: u64,
    /// The account it is installed on.
    pub account: String,
}

/// A repository an installation reaches, with the user's role on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoAccess {
    pub id: u64,
    pub full_name: String,
    /// `admin`, `maintain`, `write`, `triage` or `read` ([`role_of`]).
    pub role: String,
}

/// The installation of the App on a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    pub id: u64,
    /// The account it is installed on.
    pub account: String,
    /// What the installation was granted: permission name to `read` or
    /// `write`.
    pub permissions: BTreeMap<String, String>,
}

impl Installation {
    /// Whether the installation has `permission` at `write`.
    #[must_use]
    pub fn writes(&self, permission: &str) -> bool {
        self.permissions.get(permission).map(String::as_str) == Some("write")
    }
}

/// Which repository a minted token is restricted to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoTarget {
    /// By name (without the owner).
    Name(String),
    /// By GitHub's immutable id.
    Id(u64),
}

/// `POST /app/installations/{id}/access_tokens`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MintAsk {
    pub installation_id: u64,
    pub repository: RepoTarget,
    /// Permission name to `read` or `write`.
    pub permissions: BTreeMap<String, String>,
}

/// An installation token GitHub minted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Minted {
    pub token: GhToken,
    pub expires_at_ms: u64,
    pub repository_id: u64,
    pub full_name: String,
    /// What GitHub granted it.
    pub permissions: BTreeMap<String, String>,
}

/// A user's access to a repository, as an installation token reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collaborator {
    /// The GitHub id of the user it is about.
    pub user_id: u64,
    /// Their role: `role_name` when GitHub gives it, else `permission`
    /// (`admin`, `maintain`, `write`, `triage`, `read` or `none`).
    pub role: String,
}

/// A repository's ruleset, as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesetRef {
    pub id: u64,
    pub name: String,
}

/// The GitHub calls aura-api makes. Every call is bounded by the
/// implementation's timeouts.
#[async_trait]
pub trait GithubApi: Send + Sync {
    /// The App: `GET /app`, and its bot's id from `GET /users/<slug>[bot]`.
    async fn app(&self) -> Result<AppView, GithubError>;

    /// The user token an OAuth `code` is for.
    async fn exchange_code(&self, code: &str) -> Result<GhToken, GithubError>;

    /// `GET /user`.
    async fn user(&self, token: &GhToken) -> Result<GithubUser, GithubError>;

    /// `GET /user/installations`: the App's installations the user sees.
    async fn user_installations(
        &self,
        token: &GhToken,
    ) -> Result<Vec<UserInstallation>, GithubError>;

    /// `GET /user/installations/{id}/repositories`.
    async fn installation_repos(
        &self,
        token: &GhToken,
        installation_id: u64,
    ) -> Result<Vec<RepoAccess>, GithubError>;

    /// `GET /repos/{o}/{r}/installation`; `None` when the App isn't
    /// installed there.
    async fn repo_installation(&self, repo: &RepoName)
        -> Result<Option<Installation>, GithubError>;

    /// `POST /app/installations/{id}/access_tokens`.
    async fn mint(&self, ask: &MintAsk) -> Result<Minted, GithubError>;

    /// `GET /repos/{o}/{r}/collaborators/{login}/permission` with an
    /// installation token; `None` when GitHub knows no such user there.
    async fn collaborator(
        &self,
        token: &GhToken,
        repo: &RepoName,
        login: &str,
    ) -> Result<Option<Collaborator>, GithubError>;

    /// `DELETE /installation/token`.
    async fn revoke(&self, token: &GhToken) -> Result<(), GithubError>;

    /// `GET /repos/{o}/{r}/rulesets`, the repository's own.
    async fn rulesets(
        &self,
        token: &GhToken,
        repo: &RepoName,
    ) -> Result<Vec<RulesetRef>, GithubError>;

    /// `POST /repos/{o}/{r}/rulesets`; the new ruleset's id.
    async fn create_ruleset(
        &self,
        token: &GhToken,
        repo: &RepoName,
        body: &Value,
    ) -> Result<u64, GithubError>;

    /// `PUT /repos/{o}/{r}/rulesets/{id}`.
    async fn update_ruleset(
        &self,
        token: &GhToken,
        repo: &RepoName,
        id: u64,
        body: &Value,
    ) -> Result<(), GithubError>;
}

/// The role a repository's `permissions` object
/// (`{admin, maintain, push, triage, pull}`) gives.
#[must_use]
pub fn role_of(permissions: &Value) -> &'static str {
    let has = |name: &str| permissions[name].as_bool().unwrap_or(false);
    if has("admin") {
        "admin"
    } else if has("maintain") {
        "maintain"
    } else if has("push") {
        "write"
    } else if has("triage") {
        "triage"
    } else {
        "read"
    }
}

/// GitHub's `2016-07-11T22:14:10Z` as Unix milliseconds.
#[must_use]
pub fn parse_timestamp_ms(text: &str) -> Option<u64> {
    let text = text.strip_suffix('Z')?;
    let (date, time) = text.split_once('T')?;
    let mut date = date.split('-').map(str::parse::<i64>);
    let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let mut time = time.split(':');
    let hour: i64 = time.next()?.parse().ok()?;
    let minute: i64 = time.next()?.parse().ok()?;
    let second: f64 = time.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let whole_seconds = days * 86_400 + hour * 3_600 + minute * 60;
    let ms = whole_seconds.checked_mul(1_000)?;
    #[allow(clippy::cast_possible_truncation)] // under a minute of milliseconds
    let fraction = (second * 1_000.0) as i64;
    u64::try_from(ms + fraction).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_plain_repo_names_parse() {
        let repo = RepoName::parse("cypher-asi/aura-harness").unwrap();
        assert_eq!(repo.full(), "cypher-asi/aura-harness");
        assert!(RepoName::parse("o/r.js_x").is_some());
        for bad in [
            "", "o", "o/", "/r", "o/r/x", "o/..", "o/.", "o w/r", "o/r?x", "-x_/r",
        ] {
            assert!(RepoName::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_repos_permissions_give_its_role() {
        assert_eq!(role_of(&json!({"admin": true, "push": true})), "admin");
        assert_eq!(role_of(&json!({"maintain": true})), "maintain");
        assert_eq!(role_of(&json!({"push": true, "pull": true})), "write");
        assert_eq!(role_of(&json!({"triage": true})), "triage");
        assert_eq!(role_of(&json!({"pull": true})), "read");
        assert_eq!(role_of(&Value::Null), "read");
    }

    #[test]
    fn github_timestamps_read_as_unix_ms() {
        assert_eq!(parse_timestamp_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_timestamp_ms("2016-07-11T22:14:10Z"),
            Some(1_468_275_250_000)
        );
        assert_eq!(
            parse_timestamp_ms("2024-02-29T12:00:00Z"),
            Some(1_709_208_000_000)
        );
        assert_eq!(parse_timestamp_ms("2016-07-11 22:14:10"), None);
        assert_eq!(parse_timestamp_ms("2016-13-11T22:14:10Z"), None);
    }

    #[test]
    fn a_token_never_prints() {
        assert!(!format!("{:?}", GhToken::new("ghs_secret")).contains("ghs_secret"));
    }
}
