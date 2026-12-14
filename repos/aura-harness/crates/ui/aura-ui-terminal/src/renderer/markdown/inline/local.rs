//! A workspace path is not a portable preview. Keep the existing sandboxed
//! navigation, but never make the notice a link or probe disk while drawing.
use super::{file_link_target, Inline};
use aura_core_types::media::MediaFormat;
use ratatui::style::Style;
use std::path::Path;

fn media(path: &str) -> bool {
    MediaFormat::of_path(Path::new(path)).is_some()
}

impl Inline<'_> {
    pub(super) fn note_local(&mut self, target: Option<usize>, text: &str, style: Style) {
        if self.link.is_some() || !self.identifiers {
            return;
        }
        let local = match target.and_then(|i| self.urls.get(i)) {
            Some(url) => file_link_target(url).is_some_and(|file| media(&file.path)),
            // A Markdown destination can also be a plain relative or
            // absolute path. Don't confer clickability on an unknown URL.
            None => !text.contains("://") && !text.starts_with("aura-media:") && media(text),
        };
        if local {
            self.push("(local only) ", style.fg(self.theme.colors.muted));
        }
    }
}
