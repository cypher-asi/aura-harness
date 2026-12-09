//! [`Interaction`]: hover, press, focus, disabled and selected, fed
//! pointer and key events against a component's bounds. It yields the
//! style states and [`Activated`] when the component is clicked or its
//! key pressed.

use crate::event::{Button, Event, KeyCode};
use crate::geom::Rect;
use crate::style::{State, StateSet};

/// How a component was activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activated {
    /// A press and release of the primary button inside it
    Pointer,
    /// Enter or Space while it had focus
    Key,
}

/// The interaction state of one component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Interaction {
    hovered: bool,
    pressed: bool,
    focused: bool,
    disabled: bool,
    selected: bool,
}

impl Interaction {
    /// Feed it `event`, the component laid out at `bounds`. A disabled
    /// component is never hovered, pressed or activated.
    pub fn handle(&mut self, event: &Event, bounds: Rect) -> Option<Activated> {
        if self.disabled {
            self.hovered = false;
            self.pressed = false;
            return None;
        }
        match event {
            Event::PointerMove(at) => self.hovered = bounds.contains(*at),
            Event::PointerDown {
                at,
                button: Button::Primary,
            } => {
                self.hovered = bounds.contains(*at);
                self.pressed = self.hovered;
            }
            Event::PointerUp {
                at,
                button: Button::Primary,
            } => {
                let was = std::mem::take(&mut self.pressed);
                self.hovered = bounds.contains(*at);
                return (was && self.hovered).then_some(Activated::Pointer);
            }
            Event::PointerLeave => {
                self.hovered = false;
                self.pressed = false;
            }
            Event::Key(key) if self.focused && !key.modifiers.any() => {
                return matches!(key.code, KeyCode::Enter | KeyCode::Space)
                    .then_some(Activated::Key);
            }
            Event::Focus(focused) => self.focused = *focused,
            _ => {}
        }
        None
    }

    /// The style states it is in.
    #[must_use]
    pub const fn states(&self) -> StateSet {
        StateSet::EMPTY
            .set(State::Hover, self.hovered)
            .set(State::Pressed, self.pressed)
            .set(State::Focused, self.focused)
            .set(State::Disabled, self.disabled)
            .set(State::Selected, self.selected)
    }

    /// Whether the pointer is over it.
    #[must_use]
    pub const fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the primary button went down on it and hasn't come up.
    #[must_use]
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Whether it has focus.
    #[must_use]
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether it takes no input.
    #[must_use]
    pub const fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Whether it is selected.
    #[must_use]
    pub const fn is_selected(&self) -> bool {
        self.selected
    }

    /// Make it take no input, or take input again.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        if disabled {
            self.hovered = false;
            self.pressed = false;
        }
    }

    /// Select or unselect it.
    pub fn set_selected(&mut self, selected: bool) {
        self.selected = selected;
    }
}
