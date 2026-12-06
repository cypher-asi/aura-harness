//! The release feed: the Dev app's Features page, every change that
//! landed, newest first (`docs/release-feed.md`). A zui component laid
//! out like a zui-kit folder: its props and logic here, its node tree in
//! `view.rs`, its rules in `style.rs`.
//!
//! ```text
//!  feature   Scroll keeps its place in long chats     Jun 15, 2025
//!            The chat no longer jumps to the bottom
//!            while you read older messages.
//!            PR #312 · a1b2c3d · chat
//!
//!  bug fix   ...
//! ```
//!
//! Each entry is its kind's tag in its tone, the title and the date on
//! the first line, the summary wrapped under the title, and a meta line
//! (PR, short merge commit, area). Every tag is [`TAG_COLUMNS`] wide, so
//! the titles line up. The host hands each text as it reads; the view
//! cuts the title and wraps the summary to [`ReleaseFeedProps::width`],
//! as zui lays text out on one line.
//!
//! The page has three other bodies: loading, empty and failed, one line
//! each. The component holds no state: the host keeps which entry is
//! picked and which one the pointer is over, and finds each entry by its
//! key ([`entry_key`]) in the laid-out frame.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::rules;

use super::info::wrap;
use zui::{Component, Cx, Event, Key, Node, ViewCx};

/// Columns a tag takes: the widest label (`refactor`) and a blank
/// column after it, so every title starts in the same column.
pub const TAG_COLUMNS: usize = 9;

/// What the loading body says.
pub const LOADING: &str = "Loading what shipped…";

/// What the empty body says.
pub const EMPTY: &str = "Nothing has landed yet. Each change that lands shows here, newest first.";

/// What the line under the entries says while an older page loads.
pub const LOADING_MORE: &str = "Loading older changes…";

/// The look of a tag: the colour role its label takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagTone {
    /// The accent: something new
    Accent,
    /// The failure colour: something that was broken
    Error,
    /// The warning colour
    Warning,
    /// Muted: upkeep the user does not see
    Muted,
}

impl TagTone {
    /// The `release-tag` variant that gives the tone its colour.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Accent => "accent",
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Muted => "muted",
        }
    }
}

/// A kind's tag: its label, as shown, and its tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tag {
    pub label: &'static str,
    pub tone: TagTone,
}

/// One landed change, its texts as the host reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedEntry {
    pub tag: Tag,
    /// The short title a user reads
    pub title: String,
    /// One or two sentences on what changed, on one line
    pub summary: String,
    /// When it landed, as shown (`Jun 15, 2025`)
    pub date: String,
    /// The PR, merge commit and area, as shown
    pub meta: String,
}

/// What the line under the entries says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FeedMore {
    /// Nothing: every entry there is, or more to load on asking
    #[default]
    Nothing,
    /// An older page is loading
    Loading,
    /// An older page could not be read: why
    Failed(String),
}

/// The entries of a loaded feed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FeedList {
    /// Newest first
    pub entries: Vec<FeedEntry>,
    /// The entry picked with the keys or a click
    pub picked: Option<usize>,
    /// The entry under the pointer
    pub hovered: Option<usize>,
    pub more: FeedMore,
}

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedBody {
    /// The first page is on its way
    Loading,
    /// The feed holds nothing
    Empty,
    /// The first page could not be read: the line to show
    Failed(String),
    /// The entries
    Entries(FeedList),
}

/// What the release feed shows, and how many columns it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFeedProps {
    pub body: FeedBody,
    /// The columns the page is laid out in
    pub width: usize,
}

/// What the release feed tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseFeedMessage {
    /// An entry was pressed: its index
    Picked(usize),
}

/// The key of the whole feed, to find how tall it is laid out.
#[must_use]
pub fn feed_key() -> Key {
    Key::new("release-feed")
}

/// The key of entry `index`, to find its bounds in a laid-out frame.
#[must_use]
pub fn entry_key(index: usize) -> Key {
    Key::new("release-entry").child(index)
}

/// The release feed component.
pub struct ReleaseFeed;

impl Component for ReleaseFeed {
    type Props = ReleaseFeedProps;
    type State = ();
    type Message = ReleaseFeedMessage;

    /// A press on an entry picks it; the entries are found in the last
    /// frame, `cx.frame`.
    fn update(
        props: &ReleaseFeedProps,
        _state: &mut (),
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<ReleaseFeedMessage> {
        let Event::PointerDown { at, .. } = event else {
            return None;
        };
        let FeedBody::Entries(list) = &props.body else {
            return None;
        };
        let frame = cx.frame?;
        (0..list.entries.len())
            .find(|&index| frame.bounds(&entry_key(index)).contains(*at))
            .map(ReleaseFeedMessage::Picked)
    }

    fn view(props: &ReleaseFeedProps, _state: &(), _cx: &ViewCx<'_>) -> Node {
        view::view(props)
    }
}

/// The columns of text an entry's lines have beside its tag.
#[must_use]
pub fn text_columns(width: usize) -> usize {
    // The entry's inset on each side, the tag, and the gap after it.
    width.saturating_sub(2 + TAG_COLUMNS + 1).max(1)
}

/// `summary` broken into lines of the text's columns at `width`.
#[must_use]
pub fn summary_lines(summary: &str, width: usize) -> Vec<String> {
    wrap(summary, text_columns(width))
}
