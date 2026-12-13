//! `/github`: the user's link to Aura's GitHub App
//! ([`super::UiEvent::Github`]).
//!
//! `repo` is the open channel's project repository (`owner/name`) as the
//! UI knows it; `None` lets the session use the active agent's project
//! folder's `origin`.

/// What `/github` asks of the session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GithubAction {
    /// `/github` or `/github status`: the linked account, the repositories
    /// it reaches, and whether `repo` is among them
    Status {
        /// The repository to check, `owner/name`
        repo: Option<String>,
    },
    /// `/github connect`: link the user's GitHub account and install the
    /// App, then say whether `repo` is reached
    Connect {
        /// The repository to check once linked, `owner/name`
        repo: Option<String>,
    },
    /// `/github protect [branch]`: make `branch` of `repo` land only
    /// through the merge queue
    Protect {
        /// The repository, `owner/name`
        repo: Option<String>,
        /// The branch; `None` is `main`
        branch: Option<String>,
    },
    /// `/github disconnect`: forget the user's GitHub link
    Disconnect,
}

impl GithubAction {
    /// The repository the action is about, when the UI named one.
    #[must_use]
    pub fn repo(&self) -> Option<&str> {
        match self {
            Self::Status { repo } | Self::Connect { repo } | Self::Protect { repo, .. } => {
                repo.as_deref()
            }
            Self::Disconnect => None,
        }
    }
}
