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
//! its columns. A message another agent sent through the inbox is an
//! [`Element::Inbox`] headline the front end wraps itself, its body
//! after it as the agent's text once it is open. Colors are the theme's
//! `ratatui` colors, which the desktop already maps to pixels.
//!
//! The App builds the doc from the chat's messages with the parsers the
//! terminal's chat uses (`renderer::chat_lines::doc`), so the two front
//! ends read a message the same way.

mod attach;
mod input;
mod viewer;

pub(crate) use attach::items as attachment_items;
pub use attach::{AttachmentItem, AttachmentKey};
pub use input::{HostedInput, InputFace, InputRow, PendingThumb};
pub use viewer::{GalleryImage, HostedImage, ImageSource, MOST_IMAGE_BYTES};

use crate::components::PlanCard;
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
    /// The copy buttons the terminal drew in the block's rows, such as a
    /// boot console's on its header: empty unless it is
    /// [`BlockRole::Rows`]. A click on one asks [`ChatAction::CopyRow`]
    /// by its index here, never the row's fold.
    pub copies: Vec<RowCopy>,
    /// The rows of its [`Element::Mono`], from the first, that do
    /// something when clicked, as the terminal's do: a group's header,
    /// each of its steps, a `records for this turn` fold and the records
    /// it lists, a `… more lines` row. Empty unless it is
    /// [`BlockRole::Rows`]. A click on one asks [`ChatAction::ToggleRow`].
    pub toggles: Vec<usize>,
}

/// A copy button drawn in a block's [`Element::Mono`] rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowCopy {
    /// The row it is on, from the block's first
    pub row: usize,
    /// Its first cell, from the rows' left
    pub column: u16,
    /// Cells it takes
    pub width: u16,
}

/// A row copy button that copied a moment ago, for
/// `design::COPIED_FLASH` after the click.
#[derive(Debug, Clone, PartialEq)]
pub struct RowCopied {
    /// The block it is in
    pub block: u64,
    /// Its index in the block's [`ChatBlock::copies`]
    pub index: usize,
    /// The button as the grid draws it once copied, in its cells: the
    /// check mark and `Copied` in the accent
    pub button: Line<'static>,
}

/// The least share of the chat body the runway under its end takes, as a
/// divisor: a half. Both the grid, in rows, and a front end drawing the
/// chat, in its pixels, keep it (`app/runway.rs`); a whole body would
/// leave the view blank at the end.
pub const RUNWAY_SHARE: usize = 2;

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
    /// Who sent the block and when, over the first block of a group of
    /// messages from one sender: the front end draws the sender's avatar
    /// beside it, in the column's gutter ([`HostedChat::gutter`]). The
    /// time is left to the front end to set; `None` when it is not known.
    Header {
        sender: String,
        at_ms: Option<u64>,
        /// It is the user, whose avatar a front end may set apart (such as
        /// with a profile picture, once there are any)
        user: bool,
        /// The link, by its number in [`ChatBlock::links`], the sender's
        /// name is, to their agent's chat: `None` for the user and a
        /// label no one agent the app can open has. The avatar beside it
        /// opens the same.
        link: Option<usize>,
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
    /// A message from the harness: its kind's label and its lines
    Notice(NoticeView),
    /// An error the harness showed
    Error(Vec<Span>),
    /// The turn's model, tokens and cost. The doc puts a [`Self::Space`]
    /// over it, as the terminal leaves a blank row over its footer.
    Meta(String),
    /// Rows laid out in the terminal's cells, drawn cell by cell
    Mono(Vec<Line<'static>>),
    /// A plan the agent wrote or is writing, as a card that opens it
    /// ([`ChatAction::OpenPlan`]): its label, title and a chevron
    PlanCard(PlanCard),
    /// The headline of a message another agent sent through the inbox:
    /// the fold chevron, then the sender's code (terminal text), the
    /// verb in muted and the subject, wrapped to the chat's width. A
    /// click on it opens or closes the message
    /// ([`ChatAction::ToggleGroup`]); `open`, its body follows as the
    /// block's next elements.
    Inbox {
        open: bool,
        spans: Vec<Span>,
    },
}

/// A notice from the harness (`docs/design-system.md`, **Notice line**):
/// its kind's label, if it has one, then its lines, which hang under the
/// first line's words. Facts are terminal text, long web addresses their
/// short text with the link to the whole address.
#[derive(Debug, Clone, PartialEq)]
pub struct NoticeView {
    /// `Merge queue`, `Local git`, `Sign-in`; `None` for any other notice
    pub label: Option<Span>,
    pub lines: Vec<Vec<Span>>,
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
    /// A shade behind it
    pub bg: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// Terminal text (inline code and identifiers such as paths, commit
    /// hashes and agent codes), set in the monospace face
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

/// Columns kept left of a hosted chat's text for the senders' avatars:
/// a cell is 0.6 em wide and 1.3 em tall, so an avatar two lines tall
/// takes about 4.3 of them, and one more parts it from the text.
pub const AVATAR_GUTTER: u16 = 6;

/// The conversation as a front end that draws it itself gets it each
/// frame ([`crate::App::chat_view`]).
#[derive(Debug, Clone, PartialEq)]
pub struct HostedChat {
    pub doc: ChatDoc,
    /// The screen cells the conversation is drawn in, left blank in the
    /// grid
    pub body: ratatui::layout::Rect,
    /// The column of `body` the conversation's text runs in: the chat's
    /// side padding, width limit and centering, as the grid lays it out,
    /// less the gutter on its left
    pub text: ratatui::layout::Rect,
    /// Columns left of `text` kept for the senders' avatars: [`AVATAR_GUTTER`],
    /// or 0 on a column too narrow to spare them
    pub gutter: u16,
    /// The input box under it, which the grid still draws
    pub input: Option<ratatui::layout::Rect>,
    /// The block at the top of the body as the grid scrolled it, and
    /// how many of its rows were above the body
    pub anchor: Option<ChatAnchor>,
    /// Whether the chat is at its end, following what comes in
    pub following: bool,
    /// The working line and anything else under the last block, as rows
    pub tail: Vec<Line<'static>>,
    /// The row of `tail` that opens or folds the running thought, while
    /// the model thinks
    pub thought: Option<ThoughtRow>,
    /// The row of `tail` that opens or folds the running tool call, while
    /// one runs: the working line
    pub tool: Option<ToolRow>,
    /// The block a jump from HISTORY just landed on, while it flashes
    pub flash: Option<ChatFlash>,
    /// The code block whose copy button shows it copied, for
    /// `design::COPIED_FLASH` after the click: its block and the element
    /// in it
    pub copied: Option<(u64, usize)>,
    /// The row copy button that shows it copied, for
    /// `design::COPIED_FLASH` after the click
    pub copied_row: Option<RowCopied>,
}

/// The `show all thinking` / `hide thinking` row under the working line
/// ([`HostedChat::tail`]): a click on it asks for
/// [`ChatAction::ToggleThought`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThoughtRow {
    /// Its row in the tail
    pub row: usize,
    /// The block the running thought is in, which opens or folds with it
    pub block: u64,
}

/// The working line under the last block ([`HostedChat::tail`]) while a
/// tool call runs: a click on it asks for
/// [`ChatAction::ToggleRunningTool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolRow {
    /// Its row in the tail
    pub row: usize,
    /// The block the running tool call is in, which opens or folds with it
    pub block: u64,
}

/// The block a jump landed on, flashing in the accent for
/// `design::JUMP_FLASH` from when it landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatFlash {
    /// The block's id
    pub block: u64,
    /// When the jump landed on it
    pub started: std::time::Instant,
}

impl ChatFlash {
    /// How strong the flash is at `now`, 1 to 0: whole for one
    /// `design::FOLD`, then fading out on `design::FOLD_MOTION`.
    #[must_use]
    pub fn strength(self, now: std::time::Instant) -> f32 {
        let mut flash = zui::motion::Flash::new(crate::design::FOLD, crate::design::FOLD_MOTION);
        flash.fire(self.started);
        flash.strength(now)
    }
}

/// Where the chat is scrolled to: a block and a distance into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatAnchor {
    /// The block's id
    pub block: u64,
    /// The grid rows of it above the top of the body, the gap above it
    /// (between it and the block before, or the chat's top) counted as
    /// its own
    pub rows: usize,
    /// The grid rows the block takes, with the gap above it, so a front
    /// end that lays it out at another height scrolls through it in step
    pub of: usize,
}

impl ChatAnchor {
    /// How far into its block the top of the body is, from 0 to 1.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn share(&self) -> f32 {
        if self.of == 0 {
            return 0.0;
        }
        (self.rows as f32 / self.of as f32).clamp(0.0, 1.0)
    }
}

/// What the front end asks of the chat it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatAction {
    /// Open link `link` of block `block`: an agent code opens its agent,
    /// a file path its file over the chat, a web or mail link the
    /// system's opener, anything else nothing
    OpenLink { block: u64, link: usize },
    /// Copy the code block that is element `element` of block `block`
    CopyCode { block: u64, element: usize },
    /// Copy what copy button `index` of block `block`'s
    /// [`ChatBlock::copies`] copies, as the grid's button there does
    CopyRow { block: u64, index: usize },
    /// Open or close the steps of block `block`, or the inbox message
    /// it is ([`Element::Inbox`])
    ToggleGroup { block: u64 },
    /// Do what row `row` of block `block`'s rows does when clicked, one
    /// of its [`ChatBlock::toggles`]: open or close the group or the step
    /// it heads, or the records listed under a thought, show a listed
    /// record in the Kernel view, or show more of a part cut short
    ToggleRow { block: u64, row: usize },
    /// Open attachment `index` of block `block`: an image in the app's
    /// viewer, a file shown in the system's file manager, never run
    OpenAttachment { block: u64, index: usize },
    /// Open the plan card that is block `block` in the plan dialog
    OpenPlan { block: u64 },
    /// Fold the plan card that is block `block` when it is open, else
    /// open it ([`Element::PlanCard`]'s `open`)
    TogglePlan { block: u64 },
    /// Open the running thought, the other thoughts of its run of steps
    /// and their group (block `block`) in the conversation, or fold them
    /// when open ([`HostedChat::thought`])
    ToggleThought { block: u64 },
    /// Open the running tool call and its group (block `block`) in the
    /// conversation, or fold them when open ([`HostedChat::tool`])
    ToggleRunningTool { block: u64 },
    /// Scroll the chat
    Scroll(ChatScrollRequest),
}

/// How the front end asks the chat to scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatScrollRequest {
    /// Up (positive) or down by rows
    Rows(isize),
    PageUp,
    PageDown,
    Top,
    Bottom,
}
