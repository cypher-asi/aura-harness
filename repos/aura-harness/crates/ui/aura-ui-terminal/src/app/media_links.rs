//! `aura-media:` links in the chat: media kept in Aura's media store
//! (aura-api), which an agent links to after `publish_media`. A click
//! asks the app to fetch it ([`UiEvent::FetchMedia`]), opening videos
//! directly in the system player and showing cards for other media.
//!
//! The link names the file by its media id and a sanitized name
//! ([`MediaLink`]); the app keeps it in its cache, so a second click
//! opens at once.

use super::file_view::FileBody;
use super::{App, DetailView, FileView, NotificationType};
use crate::events::{MediaFetched, UiEvent};
use aura_core_types::media::{MediaKind, MediaLink};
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
        let url = link.to_string();
        if self.pending.videos.contains(&url) {
            return;
        }
        let asked = (self.link.event_tx.as_ref())
            .is_some_and(|tx| tx.try_send(UiEvent::FetchMedia(url.clone())).is_ok());
        if !asked {
            self.notifications.show(Some((
                "Media can't be fetched from here".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        if link
            .format()
            .is_some_and(|format| format.kind() == MediaKind::Video)
        {
            self.pending.videos.insert(url);
            self.notifications
                .show(Some((FETCHING_NOTE.to_string(), NotificationType::Success)));
        } else {
            self.open_detail(DetailView::File(Box::new(FileView::fetching(link))));
        }
    }

    /// Consume video requests before launching: duplicate or unsolicited
    /// replies must never launch a player. Cards still require a waiting view.
    pub(in crate::app) fn show_fetched_media(&mut self, fetched: MediaFetched) {
        let Some(link) = MediaLink::parse(&fetched.link) else {
            return;
        };
        if self.pending.videos.remove(&fetched.link) {
            match fetched.result {
                Ok(path) => self.play_media(&path, &link.name, MediaKind::Video),
                Err(why) => self.notifications.show(Some((
                    format!("Cannot fetch {} from Aura's media store: {why}", link.name),
                    NotificationType::Error,
                ))),
            }
            return;
        }
        let waiting = matches!(
            &self.detail.view,
            Some(DetailView::File(view)) if view.is_fetching(&fetched.link)
        );
        if !waiting {
            return;
        }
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
