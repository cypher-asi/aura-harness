//! Where the input box sat in the Chat column on the last frame, for a
//! front end that slides it out and back when the chat panel switches
//! between CHAT and a tab that keeps it away, TERMINAL or SWARM
//! (`docs/design-system.md`, Input slide).
//!
//! The terminal itself switches at once: on CHAT the box sits under the
//! chat body and the sections, its top border the rule `├──┤` over its
//! text; on TERMINAL the prompt follows the output inside the body, and
//! on SWARM nothing takes its place, and the column closes on the row the
//! box's bottom border was on. Only the rows here differ between them;
//! the column's columns, the body's first row and the bottom row stay
//! the same.

use super::App;

/// The rows of the Chat column the input box takes, as last drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputSlot {
    /// The column's first column, its left border
    pub x: u16,
    /// The column's width, both borders included
    pub width: u16,
    /// The first row inside the chat panel's body, under its top border
    pub body: u16,
    /// The rule on the input box's top, the bottom border of what is
    /// above it; `None` while the box is minimized (TERMINAL, whose
    /// prompt is in the body, and SWARM) and there is no box
    pub rule: Option<u16>,
    /// The column's last bordered row, `└──┘`, over the footer: the
    /// box's bottom border on CHAT, the body's or a section's on TERMINAL
    /// and SWARM
    pub bottom: u16,
}

impl App {
    /// Where the input box sat in the Chat column on the last frame; `None`
    /// where Home's chat column was not drawn (Profile, Settings, an open
    /// workflow).
    #[must_use]
    pub const fn input_slot(&self) -> Option<InputSlot> {
        self.areas.input_slot
    }

    /// Record where the input box sat in the Chat column this frame.
    pub(crate) fn set_input_slot(&mut self, slot: Option<InputSlot>) {
        self.areas.input_slot = slot;
    }
}
