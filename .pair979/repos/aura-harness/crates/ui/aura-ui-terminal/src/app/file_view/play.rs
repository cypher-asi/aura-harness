//! Playing the media file the file view shows, in the system's player.
//!
//! Invariants:
//! - Only a file that is media at launch (its extension and
//!   first bytes agree, `media::probe`) reaches the system's opener, so a
//!   file swapped for something else since it was opened is not opened.
//! - The opener gets an absolute path, so it never reads it as an option.
//! - On Windows the opener goes through `cmd /C start`, which reads
//!   `& | < > ^ % "` itself: a path with any of them is not opened there.
//!
//! The player reads the file from disk itself, so nothing of it is held
//! in the app's memory.

use super::{media, MediaKind};
use crate::app::{App, NotificationType};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::{Path, PathBuf};

/// Characters `cmd.exe` reads itself in a `start` argument.
const CMD_SPECIAL: [char; 7] = ['&', '|', '<', '>', '^', '%', '"'];

/// Whether `key` is the one that plays an open media file: Enter or `o`.
#[must_use]
pub(crate) fn is_play_key(key: KeyEvent) -> bool {
    let plain = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
    plain && matches!(key.code, KeyCode::Enter | KeyCode::Char('o'))
}

/// `path` as handed to the system's opener: absolute, still media, and
/// with nothing `cmd` would read when `through_cmd`. `Err` says why not.
pub(crate) fn playable_path(
    path: &Path,
    through_cmd: bool,
    kind: MediaKind,
) -> Result<PathBuf, String> {
    let absolute = std::fs::canonicalize(path).map_err(|e| format!("cannot read it: {e}"))?;
    let size = std::fs::metadata(&absolute)
        .map_err(|e| format!("cannot read it: {e}"))?
        .len();
    if media::probe(&absolute, size).is_none_or(|file| file.kind() != kind) {
        return Err("it is no longer a media file".to_string());
    }
    let text = absolute.to_string_lossy();
    if through_cmd && text.contains(CMD_SPECIAL) {
        return Err("its path has a character Windows would read as a command".to_string());
    }
    Ok(absolute)
}

impl App {
    /// Hand the media file the open view shows to the system's player,
    /// saying so, or why it can't. Returns whether a media file was open.
    pub(crate) fn play_open_media(&mut self) -> bool {
        let Some((view, _)) = self.file_view_mut() else {
            return false;
        };
        let Some(kind) = view.media().map(super::MediaFile::kind) else {
            return false;
        };
        let (path, title) = (view.path.clone(), view.title.clone());
        self.play_media(&path, &title, kind);
        true
    }

    /// The same checked Open action for chat links and media cards.
    pub(in crate::app) fn play_media(&mut self, path: &Path, title: &str, kind: MediaKind) {
        let opened = playable_path(path, cfg!(windows), kind).and_then(|path| {
            if self.chat.hold_links {
                self.chat.opened_links.push(path.display().to_string());
                return Ok(());
            }
            crate::components::image_preview::open_with_system(&path).map_err(|e| e.to_string())
        });
        let notice = match opened {
            Ok(()) => (opening(kind, title), NotificationType::Success),
            Err(why) => (
                format!("Could not open {title}: {why}"),
                NotificationType::Error,
            ),
        };
        self.notifications.show(Some(notice));
    }
}

/// What the notice says while `title`, of `kind`, opens.
fn opening(kind: MediaKind, title: &str) -> String {
    match kind {
        MediaKind::Video | MediaKind::Audio => format!("Playing {title} in the system player"),
        MediaKind::Image | MediaKind::Model => format!("Opening {title} in the system viewer"),
    }
}
