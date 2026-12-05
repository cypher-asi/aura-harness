//! A project's target branch: the branch its merge queue lands on, as the
//! Project info dialog shows it and the user edits it.

use serde::{Deserialize, Serialize};

/// Where a project's target branch came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectTargetSource {
    /// The project's own setting
    Setting,
    /// The repo's `.aura/merge-queue.toml`
    RepoConfig,
    /// The remote's default branch
    RemoteDefault,
    /// Nothing named one: the default, `main`
    #[default]
    Fallback,
}

impl ProjectTargetSource {
    /// How the Project info dialog says where it came from.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Setting => "set for this project",
            Self::RepoConfig => ".aura/merge-queue.toml",
            Self::RemoteDefault => "origin's default branch",
            Self::Fallback => "default (main)",
        }
    }
}

/// A project's target branch, for its Project info.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTargetView {
    /// The branch its merge queue lands on, and its agents ship to
    pub branch: String,
    /// Where it came from
    pub source: ProjectTargetSource,
    /// The project's own setting, when it has one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setting: Option<String>,
    /// Something to know about it, such as a branch origin lacks
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The user set a project's target branch, or cleared it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectTargetEdit {
    /// Project id
    pub project_id: String,
    /// The branch; `None` clears the setting, so it is detected again
    pub branch: Option<String>,
}
