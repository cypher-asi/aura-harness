//! The CONTEXT panel: what fills the context window of the agent on
//! screen, opened by `/context` or a click on the ring at the right end
//! of the footer ([`crate::app::hud::context_usage`]). The pointer over
//! the ring opens a card above it with the panel's own lines
//! ([`ContextCard`]), drawn into the grid as a popup in a terminal and
//! on the desktop alike. A front end that draws the ring itself reads
//! [`ContextIndicator`] and paints the ring over the cells the terminal
//! UI leaves blank.
//!
//! The card stays open while the pointer is on it, as on the ring: the
//! wheel over it scrolls its lines and a press on it opens the panel.
//! What is under it hears none of those.

use super::mouse::WHEEL_ROWS;
use super::{contains, App, Dialog, HoverTarget};
use crate::app::hud::context_usage::ContextUsage;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

/// The context ring at the right end of the footer this frame, for a
/// front end that draws the ring itself.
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
    /// Whether the pointer is on the ring or its card and no modal hides
    /// the card
    pub hovered: bool,
}

/// The card above the ring, as last drawn, and how far its lines are
/// scrolled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ContextCard {
    /// Where it was drawn, its borders included; `None` while it is shut
    area: Option<Rect>,
    /// Lines scrolled off its top
    scroll: usize,
    /// The most lines it can scroll off its top
    max_scroll: usize,
}

impl ContextCard {
    /// Scroll by `rows`, up when negative, within its lines.
    fn scroll_by(&mut self, rows: isize) {
        self.scroll = self.scroll.saturating_add_signed(rows).min(self.max_scroll);
    }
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
    /// cells blank, and the front end draws the ring from
    /// [`ContextIndicator`]; the card is drawn as a popup either way.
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

    /// Record the card drawn this frame: its area and the most lines it
    /// can scroll, or `None` when none was drawn, which takes its scroll
    /// back to the top for the next time it opens.
    pub(crate) fn set_context_card(&mut self, drawn: Option<(Rect, usize)>) {
        let card = &mut self.context_card;
        match drawn {
            Some((area, max_scroll)) => {
                card.area = Some(area);
                card.max_scroll = max_scroll;
                card.scroll = card.scroll.min(max_scroll);
            }
            None => *card = ContextCard::default(),
        }
    }

    /// Lines the card is scrolled by.
    #[must_use]
    pub(crate) const fn context_card_scroll(&self) -> usize {
        self.context_card.scroll
    }

    /// Whether the cell (`column`, `row`) is on the context card as last
    /// drawn.
    #[must_use]
    pub fn on_context_card(&self, column: u16, row: u16) -> bool {
        contains(self.context_card.area, column, row)
    }

    /// Shut the card once the pointer is on neither the ring nor the
    /// card, so a later move onto where it was does not reopen it before
    /// the next frame.
    pub(super) fn keep_context_card_with_hover(&mut self) {
        if !matches!(
            self.hover,
            Some(HoverTarget::ContextRing | HoverTarget::PlanRing)
        ) {
            self.context_card = ContextCard::default();
        }
    }

    /// `mouse` on the context card: a move keeps it open, the wheel
    /// scrolls it and a press opens the panel (a left one) or is dropped,
    /// so nothing under the card hears it. Drags and releases pass on.
    /// Returns whether it took the event.
    pub(super) fn context_card_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !self.on_context_card(mouse.column, mouse.row) {
            return false;
        }
        let rows = isize::try_from(WHEEL_ROWS).unwrap_or(isize::MAX);
        match mouse.kind {
            MouseEventKind::Moved => {}
            MouseEventKind::ScrollUp => self.context_card.scroll_by(-rows),
            MouseEventKind::ScrollDown => self.context_card.scroll_by(rows),
            MouseEventKind::Down(MouseButton::Left)
                if self.hover == Some(HoverTarget::PlanRing) =>
            {
                if let Some((_, id)) = self
                    .account
                    .refresh_rows
                    .iter()
                    .find(|(area, _)| contains(Some(*area), mouse.column, mouse.row))
                {
                    self.refresh_usage(id.clone());
                }
            }
            MouseEventKind::Down(MouseButton::Left) => self.open_context_panel(),
            MouseEventKind::Down(_) | MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {}
            MouseEventKind::Drag(_) | MouseEventKind::Up(_) => return false,
        }
        true
    }

    /// A left press on the context ring opens the panel. Returns whether
    /// it took the press.
    pub(super) fn click_context_ring(&mut self, column: u16, row: u16) -> bool {
        if contains(self.areas.plan_ring, column, row) {
            self.switch_shell_app(super::ShellApp::Profile);
            self.pick_shell_area(1);
            return true;
        }
        if !contains(self.context_ring_button(), column, row) {
            return false;
        }
        self.open_context_panel();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_scrolls_within_its_lines_and_starts_over_once_shut() {
        let mut app = App::new();
        app.set_context_card(Some((Rect::new(10, 2, 30, 6), 5)));
        app.context_card.scroll_by(3);
        app.context_card.scroll_by(3);
        assert_eq!(app.context_card_scroll(), 5, "no further than its end");
        app.context_card.scroll_by(-10);
        assert_eq!(app.context_card_scroll(), 0);

        app.context_card.scroll_by(4);
        app.set_context_card(Some((Rect::new(10, 2, 30, 8), 2)));
        assert_eq!(app.context_card_scroll(), 2, "a taller card scrolls less");
        assert!(app.on_context_card(10, 2) && app.on_context_card(39, 9));
        assert!(!app.on_context_card(40, 2));

        app.set_context_card(None);
        assert_eq!(app.context_card_scroll(), 0);
        assert!(!app.on_context_card(10, 2));
    }
}
