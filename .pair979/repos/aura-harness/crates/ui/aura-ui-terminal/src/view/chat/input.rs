//! The chat's input box, for a front end that draws its text itself
//! (phase 9 of `docs/desktop-native-chat.md`).
//!
//! The App still lays the input out in cells: where it wraps, how many
//! rows the box takes, which are shown, the `+` and stop buttons, the
//! ATTACHED strip and every hit area. With the chat hosted it leaves the
//! typed text's cells and the strip's thumbnails blank and hands them
//! over here, so the front end sets each row in its own face and draws
//! each thumbnail as pixels, while keys, clicks on the buttons, hover
//! and the attachment rules stay the App's. [`HostedInput::face`] says
//! which face: what is typed into the terminal is set in the terminal's
//! own, so it looks like the terminal's output.

use super::Span;
use crate::components::image_preview::ImagePreview;
use ratatui::layout::Rect;
use std::ops::Range;
use std::sync::Arc;

/// What the input box shows, as the front end draws it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HostedInput {
    /// The cells of the typed text: its first shown row at the top, as
    /// many rows tall as are shown, as wide as the text wraps
    pub text: Rect,
    /// The rows on screen, as the App wrapped them
    pub rows: Vec<InputRow>,
    /// The caret: which of [`Self::rows`] and the byte of its text it
    /// goes before; `None` while it is scrolled away or a modal hides it
    pub caret: Option<(usize, usize)>,
    /// What the empty input says in place of text
    pub placeholder: Option<String>,
    /// The face the typed text is set in: the chat's prose, or the
    /// terminal's own while the TERMINAL tab shows
    pub face: InputFace,
}

/// The face the input's typed text is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputFace {
    /// The chat's prose face, as the messages above the box are
    #[default]
    Prose,
    /// The terminal's own face, size and ink, as the prompt, the
    /// commands and their output around it are: what is typed into the
    /// terminal looks like what the terminal prints
    Terminal,
}

/// One row of the input as the App wrapped it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InputRow {
    pub spans: Vec<Span>,
    /// Bytes of the row's text that are an `[image N]` or `[file N]`
    /// chip, or an `@path` mention
    pub chips: Vec<Range<usize>>,
    /// Bytes of the row's text an input method is composing, not yet
    /// typed ([`crate::App::set_input_composing`]): wrapped with the
    /// typed text, so a long composition takes rows of its own
    pub composing: Option<Range<usize>>,
    /// The character of what is typed the row starts at, not counting
    /// characters being composed
    pub start: usize,
    /// Bytes of the row's text that are selected (Ctrl+A), shaded as a
    /// selection of the chat's text is
    pub selected: Option<Range<usize>>,
}

impl InputRow {
    /// The row's text.
    #[must_use]
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }
}

/// An image waiting in the ATTACHED strip, its thumbnail's cells left
/// blank for the front end to draw it in.
#[derive(Debug, Clone)]
pub struct PendingThumb {
    /// The cells of the thumbnail, its caption under them
    pub cells: Rect,
    pub image: Arc<ImagePreview>,
}

impl PartialEq for PendingThumb {
    fn eq(&self, other: &Self) -> bool {
        self.cells == other.cells && self.image.id() == other.image.id()
    }
}
