//! Selecting the native chat's text and copying it (phase 7 of
//! `docs/desktop-native-chat.md`).
//!
//! A place in the chat is a [`Mark`]: a byte of one text of one element
//! of one block, the same text the painter laid out ([`text::parts`]).
//! A selection holds marks, not pixels or rows, so it stays on its text
//! while the chat scrolls, and copying reads the doc, so blocks scrolled
//! out of sight are copied too. One selection may run over several
//! messages (decision 5).

mod light;
#[cfg(test)]
mod tests;
mod text;

pub use light::{ink_selected, ink_toward, lift_selected, light};
pub use text::line_text;
#[cfg(test)]
pub use text::part_text;

use aura_ui_terminal::view::chat::ChatDoc;

/// A place in the chat's text: byte `byte` of text `part` of element
/// `element` of block `block`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub block: u64,
    pub element: usize,
    pub part: usize,
    pub byte: usize,
}

/// A mark's place in reading order: its block's place in the doc, then
/// element, part and byte.
type Key = (usize, usize, usize, usize);

impl Mark {
    fn key(&self, doc: &ChatDoc) -> Option<Key> {
        let block = doc.blocks.iter().position(|block| block.id == self.block)?;
        Some((block, self.element, self.part, self.byte))
    }
}

/// How much a press takes: one click a character's edge, two a word,
/// three the whole of a text (a paragraph, a line of code, a row).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
    #[default]
    Char,
    Word,
    Part,
}

impl Unit {
    /// The unit of the `count`th click in a row.
    pub const fn of_clicks(count: u8) -> Self {
        match count {
            0 | 1 => Self::Char,
            2 => Self::Word,
            _ => Self::Part,
        }
    }
}

/// A selection: what the press took and what the pointer reaches now,
/// each as far as its [`Unit`] goes. It covers both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    anchor: (Mark, Mark),
    head: (Mark, Mark),
    unit: Unit,
}

impl Selection {
    /// A selection pressed at `at` in `doc`, taking `unit` round it.
    pub fn new(doc: &ChatDoc, at: Mark, unit: Unit) -> Self {
        let ends = reach(doc, at, unit);
        Self {
            anchor: ends,
            head: ends,
            unit,
        }
    }

    /// Drag its moving end to `at`.
    pub fn extend(&mut self, doc: &ChatDoc, at: Mark) {
        self.head = reach(doc, at, self.unit);
    }

    /// Its first and last place in `doc`'s order, or `None` when a block
    /// it ran over is gone.
    pub fn ends(&self, doc: &ChatDoc) -> Option<(Mark, Mark)> {
        let marks = [self.anchor.0, self.anchor.1, self.head.0, self.head.1];
        let mut keyed = Vec::with_capacity(marks.len());
        for mark in marks {
            keyed.push((mark.key(doc)?, mark));
        }
        let first = keyed.iter().min_by_key(|(key, _)| *key)?.1;
        let last = keyed.iter().max_by_key(|(key, _)| *key)?.1;
        Some((first, last))
    }

    /// The text it takes, as plain text; `None` when it takes none.
    pub fn text(&self, doc: &ChatDoc) -> Option<String> {
        let (first, last) = self.ends(doc)?;
        let text = text::copied(doc, first, last);
        (!text.is_empty()).then_some(text)
    }
}

/// The stretch round `at` that `unit` takes.
fn reach(doc: &ChatDoc, at: Mark, unit: Unit) -> (Mark, Mark) {
    let text = doc
        .blocks
        .iter()
        .find(|block| block.id == at.block)
        .and_then(|block| text::part_text(block, at.element, at.part));
    let Some(text) = text else {
        return (at, at);
    };
    let (start, end) = match unit {
        Unit::Char => return (at, at),
        Unit::Word => word(&text, at.byte),
        Unit::Part => (0, text.len()),
    };
    (Mark { byte: start, ..at }, Mark { byte: end, ..at })
}

/// The word of `text` round `byte`: a run of letters, digits and `_`,
/// a run of spaces, or one other character.
pub fn word(text: &str, byte: usize) -> (usize, usize) {
    let byte = text::clamp(text, byte);
    let Some((start, c)) = text[byte..]
        .chars()
        .next()
        .map(|c| (byte, c))
        .or_else(|| text[..byte].char_indices().next_back())
    else {
        return (byte, byte);
    };
    let class = class_of(c);
    if class == Class::Other {
        return (start, start + c.len_utf8());
    }
    let from = text[..start]
        .char_indices()
        .rev()
        .take_while(|(_, c)| class_of(*c) == class)
        .last()
        .map_or(start, |(at, _)| at);
    let to = text[start..]
        .char_indices()
        .find(|(_, c)| class_of(*c) != class)
        .map_or(text.len(), |(at, _)| start + at);
    (from, to)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Other,
}

fn class_of(c: char) -> Class {
    if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}
