//! A channel's target branch: the branch its merge queue lands on, as
//! the channel form shows it.

use serde::{Deserialize, Serialize};

/// Where a channel's target branch came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetBranchSource {
    /// A channel's setting
    Setting,
    /// The repo's `.aura/merge-queue.toml`
    RepoConfig,
    /// The remote's default branch
    RemoteDefault,
    /// Nothing named one: the default, `main`
    #[default]
    Fallback,
}

impl TargetBranchSource {
    /// How the channel form says where it came from.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Setting => "set in a channel",
            Self::RepoConfig => ".aura/merge-queue.toml",
            Self::RemoteDefault => "origin's default branch",
            Self::Fallback => "default (main)",
        }
    }
}

/// A channel's target branch as its repo resolves it, for its form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetBranchView {
    /// The branch its merge queue lands on, and its agents ship to
    pub branch: String,
    /// Where it came from
    pub source: TargetBranchSource,
    /// The setting its repo has (`aura.target`), when it has one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setting: Option<String>,
    /// Something to know about it: a branch origin lacks, or another
    /// channel on the same repo naming the branch its queue lands on
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}
