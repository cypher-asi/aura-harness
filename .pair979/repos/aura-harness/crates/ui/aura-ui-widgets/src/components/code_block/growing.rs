//! [`GrowingCodeBlock`]: a code block laid out as its lines arrive.

use super::{display_width, untabbed, CodeBox};
use crate::components::syntax::{
    drew_plain, highlights_later, plain_spans, role_spans, roles_of, run_later, syntax_for_token,
    LineHighlighter, Roles, LATER_BYTES,
};
use crate::themes::Theme;
use ratatui::text::{Line, Span};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// A code block laid out as its lines arrive, as a reply still being
/// written shows one. Each whole line is highlighted once, and the rows
/// drawn for it are kept until a longer line widens the box; only the
/// lines after them, such as one still being written, are drawn afresh.
/// Drawn, it is what [`super::CodeBlock::render_copyable`] (or `render`,
/// when it is not copyable) draws for the same lines.
///
/// On a thread that [highlights later](crate::components::syntax::highlight_later),
/// whole lines wait to be highlighted until the block is drawn, and more
/// than [`LATER_BYTES`] of them, as a chat shown again mid-block has, are
/// highlighted on another thread and drawn plain until it is done.
///
/// Its lines are styled with the theme they were added with, so a block
/// for another theme is a new one.
#[derive(Debug, Clone)]
pub struct GrowingCodeBlock {
    language: String,
    /// Where the highlighting is after the last whole line highlighted
    highlighter: Option<LineHighlighter>,
    /// Each whole line highlighted, to lay out again in a wider box
    lines: Vec<Vec<Span<'static>>>,
    /// The whole lines after those, not yet highlighted
    waiting: Vec<String>,
    /// The first of `waiting` being highlighted on another thread
    later: Option<Later>,
    /// Columns the widest whole line takes
    widest: usize,
    /// What the last draw left in place
    drawn: Option<Drawn>,
    /// Lines highlighted so far, counting the lines drawn after the whole
    /// ones
    highlighted: usize,
}

/// What a draw of a [`GrowingCodeBlock`] left in place.
#[derive(Debug, Clone)]
struct Drawn {
    /// Where it drew from
    at: usize,
    frame: CodeBox,
    /// Columns the copy button takes on the top border, when drawn
    button: Option<Range<usize>>,
    /// Whole lines whose rows were drawn
    lines: usize,
    /// Lines drawn that stay while the box does: the top border and the
    /// rows of the whole lines
    kept: usize,
}

/// The roles of lines highlighted on another thread, and where the
/// highlighting is after them; `None` when it was dropped unfinished.
type Done = Option<(Vec<Roles>, LineHighlighter)>;

/// Whole lines of a block highlighted on another thread.
#[derive(Debug, Clone)]
struct Later {
    /// How many of the lines waiting it highlights
    lines: usize,
    done: Arc<OnceLock<Done>>,
}

/// Where lines highlighted on another thread go. Dropped before they do,
/// as when its thread has too much waiting, it says so.
struct Slot(Arc<OnceLock<Done>>);

impl Drop for Slot {
    fn drop(&mut self) {
        let _ = self.0.set(None);
    }
}

impl GrowingCodeBlock {
    /// A block of `language` (as its fence names it) with no lines yet.
    #[must_use]
    pub fn new(language: &str) -> Self {
        Self {
            language: language.to_string(),
            highlighter: syntax_for_token(language).map(LineHighlighter::new),
            lines: Vec::new(),
            waiting: Vec::new(),
            later: None,
            widest: 0,
            drawn: None,
            highlighted: 0,
        }
    }

    /// Add a whole line, without its newline, highlighted after the ones
    /// before it.
    pub fn push_line(&mut self, line: &str, theme: &Theme) {
        let line = untabbed(line);
        self.widest = self.widest.max(display_width(&line));
        if highlights_later() || !self.waiting.is_empty() {
            self.waiting.push(line);
            return;
        }
        self.highlighted += 1;
        self.lines
            .push(line_spans(&mut self.highlighter, &line, theme));
    }

    /// Draw the block into `out` from `at` on: its whole lines, then
    /// `after`, the lines not yet added, such as one still being written;
    /// at most `max_width` wide, its top border carrying the copy button
    /// when `copyable` (`Some(hosted)`, see [`super::copy_button`]) and
    /// there is room. Returns the columns the button
    /// takes on the top border, `out[at]`, when it was drawn.
    ///
    /// `out[at..]` holds what the last draw from `at` put there, unless
    /// it was cut short; what the next draw may keep of it is
    /// [`Self::kept`] lines.
    pub fn draw(
        &mut self,
        out: &mut Vec<Line<'static>>,
        at: usize,
        (after, copyable): (&[&str], Option<bool>),
        (theme, max_width): (&Theme, usize),
    ) -> Option<Range<usize>> {
        self.catch_up(theme);
        let after: Vec<String> = after.iter().copied().map(untabbed).collect();
        let widest = (after.iter())
            .map(|line| display_width(line))
            .fold(self.widest, usize::max);
        let frame = CodeBox::new(&self.language, widest, max_width, copyable);
        let drawn = match self.drawn.take() {
            Some(drawn)
                if drawn.at == at && drawn.frame == frame && out.len() >= at + drawn.kept =>
            {
                out.truncate(at + drawn.kept);
                drawn
            }
            _ => {
                out.truncate(at);
                let (top, button) = frame.top(theme);
                out.push(top);
                Drawn {
                    at,
                    frame,
                    button,
                    lines: 0,
                    kept: 1,
                }
            }
        };
        for spans in &self.lines[drawn.lines..] {
            frame.push_rows(out, spans, theme);
        }
        let drawn = Drawn {
            lines: self.lines.len(),
            kept: out.len() - at,
            ..drawn
        };
        if self.waiting.is_empty() {
            let mut highlighter = self.highlighter.clone();
            for line in &after {
                self.highlighted += 1;
                frame.push_rows(out, &line_spans(&mut highlighter, line, theme), theme);
            }
        } else {
            drew_plain();
            for line in self.waiting.iter().chain(&after) {
                frame.push_rows(out, &plain_spans(line, theme), theme);
            }
        }
        out.push(frame.bottom(theme));
        let button = drawn.button.clone();
        self.drawn = Some(drawn);
        button
    }

    /// Highlight the whole lines waiting: what another thread finished,
    /// then the rest now, or on another thread when they are many and
    /// this thread highlights later.
    fn catch_up(&mut self, theme: &Theme) {
        if let Some(later) = self.later.take() {
            match later.done.get() {
                None => {
                    self.later = Some(later);
                    return;
                }
                // Dropped unfinished: start again below.
                Some(None) => {}
                Some(Some((roles, highlighter))) => {
                    let taken = self.waiting.drain(..later.lines);
                    (self.lines).extend(
                        taken
                            .zip(roles)
                            .map(|(line, roles)| role_spans(&line, roles, theme)),
                    );
                    self.highlighted += later.lines;
                    self.highlighter = Some(highlighter.clone());
                }
            }
        }
        let parses = (self.highlighter.as_ref()).is_some_and(LineHighlighter::parses);
        let bytes: usize = self.waiting.iter().map(String::len).sum();
        if parses && bytes > LATER_BYTES && highlights_later() {
            self.highlight_later();
            return;
        }
        for line in std::mem::take(&mut self.waiting) {
            self.highlighted += 1;
            self.lines
                .push(line_spans(&mut self.highlighter, &line, theme));
        }
    }

    /// Highlight the whole lines waiting on another thread, going on from
    /// where the highlighting is.
    fn highlight_later(&mut self) {
        let Some(mut highlighter) = self.highlighter.clone() else {
            return;
        };
        let lines = self.waiting.clone();
        let done = Arc::new(OnceLock::new());
        let slot = Slot(Arc::clone(&done));
        self.later = Some(Later {
            lines: lines.len(),
            done,
        });
        run_later(Box::new(move || {
            // The block holds the other reference while anything can draw it.
            if Arc::strong_count(&slot.0) == 1 {
                return;
            }
            let roles = (lines.iter())
                .map(|line| roles_of(&highlighter.tokens(line)))
                .collect();
            let _ = slot.0.set(Some((roles, highlighter)));
        }));
    }

    /// Lines from where the last draw started that the next keeps while
    /// the box stays as wide: the top border and the whole lines' rows.
    #[must_use]
    pub fn kept(&self) -> usize {
        self.drawn.as_ref().map_or(0, |drawn| drawn.kept)
    }

    /// Lines highlighted so far, counting the lines drawn after the whole
    /// ones.
    #[doc(hidden)]
    #[must_use]
    pub const fn highlighted(&self) -> usize {
        self.highlighted
    }
}

/// `line` highlighted after the lines `highlighter` went through, or in
/// plain foreground for a language with no syntax.
fn line_spans(
    highlighter: &mut Option<LineHighlighter>,
    line: &str,
    theme: &Theme,
) -> Vec<Span<'static>> {
    match highlighter {
        Some(highlighter) => highlighter.spans(line, theme),
        None => plain_spans(line, theme),
    }
}

#[cfg(test)]
mod tests;
