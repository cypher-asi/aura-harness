//! Events about a channel's project folder and repository
//! ([`UiEvent::ChannelProject`](super::UiEvent::ChannelProject)).

use std::path::PathBuf;

/// What the UI asks about a channel's project.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ChannelProjectEvent {
    /// Inspect `folder` without changing it; `generation` identifies the
    /// selection.
    ProbeCheckout {
        /// Which choice of folder this answers
        generation: u64,
        /// The folder chosen
        folder: PathBuf,
    },
    /// Verify a new GitHub owner/name for the channel's project (Info →
    /// Project's edit). The project folder and its origin stay as they
    /// are; the name is checked against the repository's GitHub id.
    RefreshRepository {
        /// The channel whose project it is
        channel_id: String,
        /// The repository's name now, `owner/name`
        candidate: String,
        /// The repository's GitHub id the user expects: optional, and only
        /// compared with the id GitHub reports
        repository_id: Option<u64>,
    },
}
