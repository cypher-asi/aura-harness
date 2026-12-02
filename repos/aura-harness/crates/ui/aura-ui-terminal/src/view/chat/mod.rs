//! What the chat shows, for a front end that draws the chat itself.
//!
//! A [`ChatDoc`] is the conversation as blocks of elements: paragraphs,
//! headings, list items, quotes, code, tables, attachments and the rest,
//! with no cells in them, so a front end lays the text out in its own
//! units (the desktop in pixels). Each block is kept by its id and
//! revision, like the terminal's chat lines, so a frame rebuilds only the
//! blocks that changed.
//!
//! Steps the agent took, diffs, shell runs and boot consoles stay as the
//! terminal draws them, in [`Element::Mono`] rows, so tool output keeps
//! its columns. Colors are the theme's `ratatui` colors, which the
//! desktop already maps to pixels.
//!
//! The App builds the doc from the chat's messages with the parsers the
//! terminal's chat uses (`renderer::chat_lines::doc`), so the two front
//! ends read a message the same way.

mod attach;

pub(crate) use attach::items as attachment_items;
pub use attach::{AttachmentItem, AttachmentKey};

use crate::events::AttachmentKind;
use ratatui::style::Color;
use ratatui::text::Line;
use std::sync::Arc;

/// The conversation as the chat shows it, oldest block first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatDoc {
    pub blocks: Vec<Arc<ChatBlock>>,
}

/// One message, or a run of agent steps drawn as a group.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatBlock {
    /// The id of its first message, which stays while it changes
    pub id: u64,
    /// Changes whenever what the block shows does
    pub revision: u64,
    pub role: BlockRole,
    pub elements: Vec<Element>,
    /// Where the block's links go, by the number its spans carry
    pub links: Vec<Arc<str>>,
}

/// Who a block is from, which decides how it is set off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockRole {
    /// What the user sent, drawn on a band
    User,
    /// The agent's reply
    Agent,
    /// A notice or error from the harness
    System,
    /// Steps, diffs, shell runs or a boot console, as the terminal draws
    /// them
    Rows,
}

/// One element of a block, drawn under the one before.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// Who sent the block and when: `@ CO1 · 3m ago`. The time is left
    /// to the front end so it can tick on its own; `None` for a post's
    /// author label, which has no time.
    Header {
        sender: String,
        at_ms: Option<u64>,
    },
    /// A line of flowing text, wrapped to the chat's width
    Paragraph(Vec<Span>),
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    /// A list item: its marker (`•`, `◦`, `1.`), its depth from 0, and a
    /// task's box, checked or not
    List {
        marker: String,
        depth: u16,
        task: Option<bool>,
        spans: Vec<Span>,
    },
    /// A quoted line, `depth` bars deep
    Quote {
        depth: u16,
        spans: Vec<Span>,
    },
    /// A horizontal rule
    Rule,
    /// A blank line's height between two elements, where the terminal
    /// leaves a blank row
    Space,
    Code(CodeView),
    Table(TableView),
    /// What a sent message carries, after its text
    Attachments(Vec<AttachmentItem>),
    /// A one-line message from the harness
    Notice(Vec<Span>),
    /// An error the harness showed
    Error(Vec<Span>),
    /// The turn's model, tokens and cost
    Meta(String),
    /// Rows laid out in the terminal's cells, drawn cell by cell
    Mono(Vec<Line<'static>>),
}

/// A fenced code block.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeView {
    /// As written after the fence; may be empty
    pub language: String,
    /// Each line's highlighted spans
    pub lines: Vec<Vec<Span>>,
    /// What its copy button copies
    pub copy: Arc<str>,
}

/// A pipe table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableView {
    /// Each column's cell in the header row
    pub header: Vec<Vec<Span>>,
    /// Each body row's cells, as many as the header's
    pub rows: Vec<Vec<Vec<Span>>>,
    pub alignments: Vec<ColumnAlign>,
}

/// How a table column's cells sit in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnAlign {
    Left,
    Center,
    Right,
}

/// A stretch of text in one style.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
    /// The link it belongs to, by its number in [`ChatBlock::links`]
    pub link: Option<usize>,
}

/// How a span is set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpanStyle {
    /// Its color; `None` is the chat's text color
    pub fg: Option<Color>,
    /// A shade behind it, such as inline code's
    pub bg: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// Inline code, set in the monospace face
    pub code: bool,
}

impl Span {
    /// `text` in `style`, linking nowhere.
    #[must_use]
    pub fn plain(text: impl Into<String>, style: SpanStyle) -> Self {
        Self {
            text: text.into(),
            style,
            link: None,
        }
    }
}

impl ChatBlock {
    /// The attachments the block shows, if it has any.
    #[must_use]
    pub fn attachments(&self) -> &[AttachmentItem] {
        self.elements
            .iter()
            .find_map(|element| match element {
                Element::Attachments(items) => Some(items.as_slice()),
                _ => None,
            })
            .unwrap_or(&[])
    }

    /// How many of its attachments are of `kind`.
    #[must_use]
    pub fn count_of(&self, kind: AttachmentKind) -> usize {
        self.attachments()
            .iter()
            .filter(|item| item.kind == kind)
            .count()
    }
}
