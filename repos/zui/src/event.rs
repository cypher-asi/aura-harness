//! [`Event`]s a component's update is fed: pointer, wheel, keys and text,
//! in the backend's units.

use crate::geom::Point;

/// A pointer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
}

/// Modifier keys held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// The Super, Command or Windows key
    pub meta: bool,
}

impl Modifiers {
    /// Whether any is held.
    #[must_use]
    pub const fn any(self) -> bool {
        self.shift || self.ctrl || self.alt || self.meta
    }
}

/// A key, by what it does rather than where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode {
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Char(char),
}

/// A key pressed, with the modifiers held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub modifiers: Modifiers,
}

impl Key {
    /// `code` with no modifier.
    #[must_use]
    pub const fn plain(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: Modifiers {
                shift: false,
                ctrl: false,
                alt: false,
                meta: false,
            },
        }
    }
}

/// Something that happened to the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The pointer moved to a point
    PointerMove(Point),
    /// A button went down at a point
    PointerDown { at: Point, button: Button },
    /// A button came up at a point
    PointerUp { at: Point, button: Button },
    /// The pointer left the window
    PointerLeave,
    /// The wheel or a touchpad scrolled by a delta, positive down and
    /// right
    Wheel { at: Point, delta: Point },
    /// A key was pressed while the component had focus
    Key(Key),
    /// Text was typed while the component had focus
    Text(String),
    /// The component gained (`true`) or lost focus
    Focus(bool),
    /// Time passed: a frame of a running motion
    Tick,
}

impl Event {
    /// Where the pointer is, for a pointer or wheel event.
    #[must_use]
    pub const fn position(&self) -> Option<Point> {
        match self {
            Self::PointerMove(at)
            | Self::PointerDown { at, .. }
            | Self::PointerUp { at, .. }
            | Self::Wheel { at, .. } => Some(*at),
            _ => None,
        }
    }

    /// A press of `code` with no modifier.
    #[must_use]
    pub const fn key(code: KeyCode) -> Self {
        Self::Key(Key::plain(code))
    }

    /// The primary button going down at `at`.
    #[must_use]
    pub const fn press(at: Point) -> Self {
        Self::PointerDown {
            at,
            button: Button::Primary,
        }
    }

    /// The primary button coming up at `at`.
    #[must_use]
    pub const fn release(at: Point) -> Self {
        Self::PointerUp {
            at,
            button: Button::Primary,
        }
    }
}
