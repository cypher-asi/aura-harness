//! The CONTEXT panel: what fills the context window of the agent on
//! screen, opened by `/context` or a click on the ring at the right end
//! of the footer ([`crate::app::hud::context_usage`]). The
//! pointer over the ring shows the same in a card above it. A front end
//! that draws the ring itself reads [`ContextIndicator`] and paints it
//! over the cells the terminal UI leaves blank.

use super::{contains, App, Dialog};
use crate::app::hud::context_usage::ContextUsage;
use ratatui::layout::Rect;

/// One part of the context, as the ring's card lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextShare {
    /// The part's name
    pub label: &'static str,
    /// Its tokens, already formatted
    pub tokens: String,
    /// Its tokens, for the stacked bar
    pub weight: u64,
    /// Its colour, RGBA
    pub color: [u8; 4],
    /// Whether the card gives it a row. Free space is only in the bar.
    pub row: bool,
}

/// The context ring at the right end of the footer this frame, for a
/// front end that draws the ring and its card itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextIndicator {
    /// Cells the ring and its share occupy
    pub area: Rect,
    /// How full the window is, when it is known
    pub percent: Option<u8>,
    /// Colour of the ring and the share, RGBA. It warns from 75%.
    pub color: [u8; 4],
    /// `25%` beside the ring, or `50.0k` when the window is unknown
    pub share: String,
    /// `25% full`, or empty when the window is unknown
    pub summary_left: String,
    /// `50.0k / 200k tokens`, or `50.0k tokens` when the window is unknown.
    /// An estimate starts with `~`.
    pub summary_right: String,
    /// The parts with tokens, free space included for the bar
    pub parts: Vec<ContextShare>,
    /// Whether the pointer is on the ring and no modal hides the card
    pub hovered: bool,
}

impl App {
    /// Open the CONTEXT panel.
    pub(crate) fn open_context_panel(&mut self) {
        self.open_dialog(Dialog::Context);
    }

    /// The context of the agent on screen, part by part, against its
    /// model's window; `None` before anything filled it.
    #[must_use]
    pub(crate) fn context_usage(&self) -> Option<ContextUsage> {
        let window = self.current_model_option().and_then(|m| m.context_window);
        ContextUsage::of(&self.hud, window)
    }

    /// Leave the context ring to the front end. The terminal UI keeps its
    /// cells blank, and the front end draws the ring and the card from
    /// [`ContextIndicator`].
    pub fn set_host_rings(&mut self, on: bool) {
        self.host.rings = on;
    }

    #[must_use]
    pub const fn host_rings(&self) -> bool {
        self.host.rings
    }

    /// Record where the footer drew the context ring and its share this
    /// frame, `None` when it drew none.
    pub(crate) fn set_context_ring_area(&mut self, area: Option<Rect>) {
        self.areas.context_ring = area;
    }

    /// Where the footer last drew the context ring.
    #[must_use]
    pub(crate) const fn context_ring_area(&self) -> Option<Rect> {
        self.areas.context_ring
    }

    /// The button around the ring as last drawn: its cells and a column
    /// either side, as the placement switch's, lit under the pointer and
    /// taking its clicks.
    #[must_use]
    pub(crate) fn context_ring_button(&self) -> Option<Rect> {
        self.areas.context_ring.map(super::padded_button)
    }

    /// What a front end draws for the ring this frame.
    pub(crate) fn set_context_indicator(&mut self, indicator: Option<ContextIndicator>) {
        self.context_indicator = indicator;
    }

    /// The ring a front end draws itself this frame, `None` when the
    /// footer shows none.
    #[must_use]
    pub fn context_indicator(&self) -> Option<&ContextIndicator> {
        self.context_indicator.as_ref()
    }

    /// A left press on the context ring opens the panel. Returns whether
    /// it took the press.
    pub(super) fn click_context_ring(&mut self, column: u16, row: u16) -> bool {
        if !contains(self.context_ring_button(), column, row) {
            return false;
        }
        self.open_context_panel();
        true
    }
}
