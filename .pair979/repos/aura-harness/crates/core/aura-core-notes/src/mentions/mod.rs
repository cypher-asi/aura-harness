//! Tags, mentions and links in a note's text, and directives:
//!
//! - `#topic` and `#[multi word]` tag a topic;
//! - `@name` and `@[multi word]` mention a person or an agent (which one
//!   is the index's call: it knows the agents);
//! - `[[file]]` and `[[file|shown text]]` link another note;
//! - a line opening with `@name:` is a directive to that agent. It is
//!   recorded with its text and never run.
//!
//! Nothing inside inline code or a fenced code block counts. A `#` or `@`
//! counts only at the start of the text or after a character that can't
//! be part of a word, so `a@b.com`, `C#` and `issue#4` aren't mentions; a
//! `#` tag must start with a letter, so headings (`# x`) and `#4` aren't
//! tags either.

mod scan;

#[cfg(test)]
mod tests;

pub use scan::{directives, mentions};

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// What opened a mention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sigil {
    /// `#`: a topic
    #[serde(rename = "#")]
    Hash,
    /// `@`: a person or an agent
    #[serde(rename = "@")]
    At,
    /// `[[`: a link to a file
    #[serde(rename = "[[")]
    Link,
}

impl Sigil {
    /// How it is written.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hash => "#",
            Self::At => "@",
            Self::Link => "[[",
        }
    }
}

/// One tag, mention or link in a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    /// What opened it
    pub sigil: Sigil,
    /// The label as written, without sigil or brackets (`multi word`,
    /// `notes/plan` for `[[notes/plan|Plan]]`)
    pub label: String,
    /// The label folded for matching ([`crate::canonical_label`])
    pub canonical: String,
    /// The bytes of the whole mention, sigil and brackets included
    pub range: Range<usize>,
    /// The 0-based line it is on
    pub line: u32,
}

/// A line opening with `@name:`: words for an agent, kept and never run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Directive {
    /// The agent's label, as written
    pub target: String,
    /// The label folded for matching
    pub canonical: String,
    /// What follows the colon, trimmed
    pub text: String,
    /// The 0-based line
    pub line: u32,
    /// The bytes of the whole line
    pub range: Range<usize>,
}
