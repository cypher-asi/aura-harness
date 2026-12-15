//! A media file kept in Aura's media store, fetched for an `aura-media:`
//! link in the chat ([`UiEvent::FetchMedia`](super::UiEvent::FetchMedia),
//! answered by [`UiCommand::MediaFetched`](super::UiCommand::MediaFetched)).

use std::path::PathBuf;

/// What [`UiEvent::FetchMedia`](super::UiEvent::FetchMedia) fetched.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MediaFetched {
    /// The `aura-media:` link, as asked for
    pub link: String,
    /// Where the whole file is on this computer, or why it isn't
    pub result: Result<PathBuf, String>,
}
