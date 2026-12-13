//! `aura-media:` links in the chat: media kept in Aura's media store
//! (aura-api), which an agent links to after `publish_media`. A click
//! asks the app to fetch it ([`UiEvent::FetchMedia`]), shows the file
//! view saying so, and once it is on this computer shows its media card,
//! from which it plays in the system player.
//!
//! The link names the file by its media id and a sanitized name
//! ([`MediaLink`]); the app keeps it in its cache, so a second click
//! opens at once.

use super::file_view::FileBody;
use super::{App, DetailView, FileView, NotificationType};
use crate::events::{MediaFetched, UiEvent};
use aura_core_types::media::MediaLink;
use std::path::{Path, PathBuf};

/// What the file view shows while the media is fetched.
const FETCHING_NOTE: &str = "Fetching it from Aura's media store…";

impl FileView {
    /// The view of `link` while it is fetched. Its path is the link
    /// itself, so the answer finds it.
    #[must_use]
    pub fn fetching(link: &MediaLink) -> Self {
        let mut view = Self::snapshot(&link.name, "", "", 1);
        view.path = PathBuf::from(link.to_string());
        view.body = FileBody::Note(FETCHING_NOTE.to_string());
        view.language = None;
        view
    }

    /// Whether the view waits for media `link` to be fetched.
    #[must_use]
    pub fn is_fetching(&self, link: &str) -> bool {
        self.path == Path::new(link)
            && matches!(&self.body, FileBody::Note(note) if note == FETCHING_NOTE)
    }
}

impl App {
    /// Fetch the media `link` names and show it once it is here.
    pub(in crate::app) fn open_media_link(&mut self, link: &MediaLink) {
        let asked = (self.link.event_tx.as_ref())
            .is_some_and(|tx| tx.try_send(UiEvent::FetchMedia(link.to_string())).is_ok());
        if !asked {
            self.notifications.show(Some((
                "Media can't be fetched from here".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        self.open_detail(DetailView::File(Box::new(FileView::fetching(link))));
    }

    /// Show media the app fetched, when its view still waits for it: its
    /// card, or why it couldn't be fetched.
    pub(in crate::app) fn show_fetched_media(&mut self, fetched: MediaFetched) {
        let waiting = matches!(
            &self.detail.view,
            Some(DetailView::File(view)) if view.is_fetching(&fetched.link)
        );
        let Some(link) = MediaLink::parse(&fetched.link).filter(|_| waiting) else {
            return;
        };
        let view = match fetched.result {
            Ok(path) => {
                let mut view = FileView::load(&path, None);
                view.title = link.name;
                view
            }
            Err(why) => {
                let mut view = FileView::fetching(&link);
                view.body =
                    FileBody::Note(format!("Cannot fetch it from Aura's media store: {why}"));
                view
            }
        };
        self.detail.view = Some(DetailView::File(Box::new(view)));
    }
}

#[cfg(test)]
mod tests;
