//! Rich text: a line of [`Run`]s, each with a look its data gives it.
//!
//! A node's colours come from the theme. Some text's look is its data's,
//! not the design's: highlighted code, markdown, a terminal's output, a
//! status in the colour the app reports. A run carries that look, as
//! [`super::Node::tint`] carries a colour: its own text colour, a
//! backdrop and marks. What a run leaves unset is what is under it: the
//! node's text colour on a pixel backend, the cell's own in a terminal.
//! A terminal keeps a run's underline colour even where it draws no
//! underline, so a front end reading its cells finds it there.

use crate::geom::Color;

/// How a run's text is marked, beside its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Fainter than the colour says
    pub dim: bool,
    /// Its colour and backdrop swapped
    pub reversed: bool,
    pub crossed_out: bool,
}

impl Marks {
    /// No marks.
    pub const NONE: Self = Self {
        bold: false,
        italic: false,
        underline: false,
        dim: false,
        reversed: false,
        crossed_out: false,
    };

    /// Whether it marks nothing.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self == Self::NONE
    }
}

/// A stretch of text with its own look.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Run {
    pub text: String,
    /// Its colour; `None` is the colour under it
    pub color: Option<Color>,
    /// The colour behind it; `None` leaves what is behind it
    pub backdrop: Option<Color>,
    pub marks: Marks,
    /// The colour of its underline, as CSS's `text-decoration-color`;
    /// `None` is its text's
    pub decoration: Option<Color>,
}

impl Run {
    /// `text` in the colour under it.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// `text` in `color`.
    #[must_use]
    pub fn colored(text: impl Into<String>, color: Color) -> Self {
        Self {
            color: Some(color),
            ..Self::plain(text)
        }
    }

    /// `self` on `backdrop`.
    #[must_use]
    pub const fn on(mut self, backdrop: Color) -> Self {
        self.backdrop = Some(backdrop);
        self
    }

    /// `self` with `marks`.
    #[must_use]
    pub const fn marked(mut self, marks: Marks) -> Self {
        self.marks = marks;
        self
    }
}
