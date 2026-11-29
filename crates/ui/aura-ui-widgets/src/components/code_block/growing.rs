//! [`GrowingCodeBlock`]: a code block laid out as its lines arrive.

use super::{display_width, line_spans, untabbed, CodeBox};
use crate::components::syntax::{syntax_for_token, LineHighlighter};
use crate::themes::Theme;
use ratatui::text::{Line, Span};
use std::ops::Range;

/// A code block laid out as its lines arrive, as a reply still being
/// written shows one. Each whole line is highlighted once, and the rows
/// drawn for it are kept until a longer line widens the box; only the
/// lines after them, such as one still being written, are drawn afresh.
/// Drawn, it is what [`super::CodeBlock::render_copyable`] (or `render`,
/// when it is not copyable) draws for the same lines.
///
/// Its lines are styled with the theme they were added with, so a block
/// for another theme is a new one.
#[derive(Debug, Clone)]
pub struct GrowingCodeBlock {
    language: String,
    /// Where the highlighting is after the last whole line
    highlighter: Option<LineHighlighter>,
    /// Each whole line highlighted, to lay out again in a wider box
    lines: Vec<Vec<Span<'static>>>,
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

impl GrowingCodeBlock {
    /// A block of `language` (as its fence names it) with no lines yet.
    #[must_use]
    pub fn new(language: &str) -> Self {
        Self {
            language: language.to_string(),
            highlighter: syntax_for_token(language).map(LineHighlighter::new),
            lines: Vec::new(),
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
        self.highlighted += 1;
        self.lines
            .push(line_spans(&mut self.highlighter, &line, theme));
    }

    /// Draw the block into `out` from `at` on: its whole lines, then
    /// `after`, the lines not yet added, such as one still being written;
    /// at most `max_width` wide, its top border carrying the copy button
    /// when `copyable` and there is room. Returns the columns the button
    /// takes on the top border, `out[at]`, when it was drawn.
    ///
    /// `out[at..]` holds what the last draw from `at` put there, unless
    /// it was cut short; what the next draw may keep of it is
    /// [`Self::kept`] lines.
    pub fn draw(
        &mut self,
        out: &mut Vec<Line<'static>>,
        at: usize,
        (after, copyable): (&[&str], bool),
        (theme, max_width): (&Theme, usize),
    ) -> Option<Range<usize>> {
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
        let mut highlighter = self.highlighter.clone();
        for line in &after {
            self.highlighted += 1;
            frame.push_rows(out, &line_spans(&mut highlighter, line, theme), theme);
        }
        out.push(frame.bottom(theme));
        let button = drawn.button.clone();
        self.drawn = Some(drawn);
        button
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
