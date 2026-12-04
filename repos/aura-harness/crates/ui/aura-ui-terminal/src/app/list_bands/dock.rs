//! A drawer docked under the chat, recorded as a band.
//!
//! The to-do drawer and the queued-messages panel are lists between two
//! horizontal borders, drawn after the panels' bands were copied. Each
//! records its own band over its rows once it drew them
//! ([`App::dock_band`]), its header and fold rows as headings, and copies
//! its cells there and then, so only what is drawn over it later (a menu,
//! a notice) reads as covered.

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
}
