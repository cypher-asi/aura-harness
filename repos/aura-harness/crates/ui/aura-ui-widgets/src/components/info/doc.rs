//! What an info body was asked to show, block by block.
//!
//! Every call that adds to an [`Info`] is kept as an [`InfoBlock`], so a
//! front end that sets documents out itself gets what each part of one
//! is (a section, a fact and how its value reads, a bar, a link) rather
//! than its lines. Laid out again at the width it was built for, an
//! [`InfoDoc`] makes the very lines the [`Info`] made.

use super::{Info, Value};
use crate::components::StatusDot;
use crate::themes::Theme;
use ratatui::style::Color;
use ratatui::text::Line;

/// Where a button is drawn: its line among the document's, then its first
/// column and width on that line.
pub type ButtonSpot = (usize, u16, u16);

/// One part of an info body, as it was added ([`Info`]'s method of the
/// same name says how it is drawn).
#[derive(Debug, Clone, PartialEq)]
pub enum InfoBlock {
    Title(String),
    Status(String),
    Note(String),
    Section {
        title: String,
        note: Option<String>,
    },
    MarkedSection {
        dot: StatusDot,
        title: String,
        note: Option<String>,
    },
    Link {
        text: String,
        hovered: bool,
    },
    /// A fact whose value is a link; an `agent`'s lights in the accent
    LinkFact {
        label: String,
        value: String,
        hovered: bool,
        agent: bool,
    },
    Fact {
        label: String,
        value: String,
        kind: Value,
    },
    Bar {
        label: String,
        percent: u8,
        value: String,
        kind: Value,
    },
    Item {
        text: String,
        detail: Option<String>,
    },
    Text {
        text: String,
        kind: Value,
    },
    Marked {
        glyph: String,
        color: Color,
        name: String,
        name_width: usize,
        detail: String,
    },
    Actions(Vec<(char, String)>),
    /// Buttons by label, and whether the pointer is over each
    Buttons(Vec<(String, bool)>),
    /// Lines drawn elsewhere, laid out for [`Info::indented_width`]
    Indented(Vec<Line<'static>>),
    /// Lines already laid out, kept as they are
    Lines(Vec<Line<'static>>),
    Blank,
}

/// An info body as what it was asked to show: its blocks and how it sets
/// them.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoDoc {
    /// Columns of a fact's label
    pub label_width: usize,
    /// Long values wrap under themselves instead of being cut
    pub wrap_values: bool,
    /// Its words are in a side panel's gray ([`Info::side_panel`])
    pub side_panel: bool,
    /// Its sections are headed as a list's are ([`Info::list_headings`])
    pub list_headings: bool,
    pub blocks: Vec<InfoBlock>,
}

impl InfoDoc {
    /// The document's lines `width` columns wide, as the [`Info`] built at
    /// that width laid them out.
    #[must_use]
    pub fn lines(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let mut info = Info::new(width, theme).label_width(self.label_width);
        if self.wrap_values {
            info = info.wrap_values();
        }
        if self.side_panel {
            info = info.side_panel();
        }
        if self.list_headings {
            info = info.list_headings();
        }
        for block in &self.blocks {
            info.lay_out(block);
        }
        info.lines
    }
}
