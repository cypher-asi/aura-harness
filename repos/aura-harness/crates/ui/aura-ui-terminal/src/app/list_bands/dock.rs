//! A drawer docked under the chat, recorded as a band.
//!
//! The to-do drawer and the queued-messages panel are lists between two
//! horizontal borders, drawn after the panels' bands were copied. Each
//! records its own band over its rows once it drew them
//! ([`App::dock_band`]), its header and fold rows as headings, and copies
//! its cells there and then, so only what is drawn over it later (a menu,
//! a notice) reads as covered.
//!
//! The list right under the chat's bottom line starts under that line's
//! row, never on its stroke ([`App::clear_chat_line`]): the line holds
//! `↓ N lines below` while the chat is scrolled up, and the list keeps
//! the same gap under it whether or not the label shows, so the label
//! coming or going moves neither the list nor its rows. A list there
//! folded to its header alone ends over its own bottom border's row too
//! ([`ListBand::clears_foot`]), so the header sits midway between the two
//! strokes, as much room above its text as below.

use super::{App, ListBand, ListPitch};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

impl App {
    /// The pitch the front end draws lists at.
    #[must_use]
    pub(crate) const fn list_pitch(&self) -> ListPitch {
        self.panels.list_bands.pitch
    }

    /// At a taller pitch, record a drawer in `panel` whose rows are
    /// `rows`, the first `shown` of them drawn in and `heads` (from the
    /// top) holding its header and fold rows, as a band: its lines at the
    /// two-line pitch, its heads a single-line row tall, the first one
    /// leading it. Its cells are copied from `buffer` as drawn. Without a
    /// taller pitch, as in a terminal, nothing is recorded.
    pub(crate) fn dock_band(
        &mut self,
        buffer: &Buffer,
        (panel, rows): (Rect, Rect),
        (shown, heads): (u16, Vec<u16>),
    ) {
        let pitch = self.panels.list_bands.pitch;
        if !pitch.is_tall() || rows.height == 0 || shown == 0 {
            return;
        }
        let left = panel.x.min(rows.x);
        let right = panel.right().max(rows.right());
        let shown = shown.min(rows.height);
        let mut band = ListBand::new(left..right, rows.y..rows.bottom(), (shown, pitch.tall(2)));
        band.single = pitch.tall(1);
        band.heads = heads.into_iter().filter(|&k| k < shown).collect();
        band.lead = (band.heads.first() == Some(&0)).then(|| pitch.tall(1));
        band.capture(buffer);
        self.panels.list_bands.bands.push(band);
    }

    /// Have the band right under the bottom line of `chat` (the chat
    /// panel, borders included) start under that line's row
    /// ([`ListBand::clears_top`]), whether or not it holds the chat's
    /// `↓ N lines below`, and, folded to its header, end over its own
    /// bottom border's row ([`ListBand::clears_foot`]). Without a band
    /// there, as in a terminal, nothing changes.
    pub(crate) fn clear_chat_line(&mut self, chat: Rect) {
        let columns = chat.x..chat.right();
        let under = self.panels.list_bands.bands.iter_mut().filter(|band| {
            band.rows.start == chat.bottom()
                && band.columns.start < columns.end
                && columns.start < band.columns.end
        });
        for band in under {
            band.clears_top = true;
            band.clears_foot = is_header_alone(band);
        }
    }
}

/// Whether `band` is a drawer folded to its header: one grid row, its
/// heading, and nothing pinned under it.
fn is_header_alone(band: &ListBand) -> bool {
    band.rows.len() == 1 && band.shown == 1 && band.heads == [0] && !band.pinned
}
