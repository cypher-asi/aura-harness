//! A document followed by a run's output, as the merge over the chat
//! and the merge runner's panel show them. Every line wraps at words and
//! paths with a hanging indent (`super::super::wrap`).
//!
//! The document (the head) is short and laid out whole. The output (the
//! body) is held by the run itself: its row counts come from the
//! [`OutputRows`] kept between frames, and its lines are wrapped and
//! styled only when they are on screen. Each line is counted and drawn
//! as it is shown (`run_output::shown_text`), so the kept counts always
//! match the rows drawn.
//!
//! Under both, a runway of blank lines a row each (`app/runway.rs`) is
//! part of what scrolls: scrolled to the end, a gap as large as the
//! chat's shows under the newest line; scrolled up, the text runs on
//! down to the panel's edge. The runway is no line of the run: only
//! [`RunSource::content_len`] lines are counted to the user.

use super::super::wrap::{hang_row_count, hang_wrap, lead_row_count, lead_rows};
use crate::app::OutputRows;
use crate::events::RunOutputView;
use crate::renderer::run_output::{shown_text, styled, OutputLook};
use ratatui::text::Line;

/// Columns a run's output line is indented by, as a document's section
/// indents its lines.
const OUTPUT_LEAD: usize = 2;

/// Rows a whole line of a run's output takes in a view `width` wide:
/// what [`OutputRows`] counts.
pub(in crate::renderer::detail) fn output_line_rows(line: &str, width: usize) -> usize {
    lead_row_count(&shown_text(line), OUTPUT_LEAD, width)
}

/// A document, then a run's output.
pub(in crate::renderer::detail) struct RunSource<'a> {
    /// The document's lines
    pub head: Vec<Line<'a>>,
    /// The output under it, when there is any to show
    pub body: Option<RunBody<'a>>,
    /// Blank lines, a row each, after the document and its output
    pub runway: usize,
}

/// The lines of a run shown under a document.
pub(in crate::renderer::detail) struct RunBody<'a> {
    pub run: &'a RunOutputView,
    /// Its rows, synced to the run at the width drawn
    pub rows: &'a OutputRows,
    /// The run's first line shown; those before are left out
    pub from: usize,
    /// How its lines read
    pub look: OutputLook,
}

impl RunBody<'_> {
    fn len(&self) -> usize {
        self.run.len().saturating_sub(self.from)
    }

    /// Rows of its line `index`.
    fn rows(&self, index: usize, width: usize) -> usize {
        let line = self.from + index;
        if line < self.run.lines.len() {
            return self.rows.rows(line);
        }
        self.run
            .partial_line()
            .map_or(1, |partial| output_line_rows(&partial, width))
    }

    /// Rows of its lines before `index`.
    fn rows_before(&self, index: usize, width: usize) -> usize {
        let whole = self.run.lines.len();
        let line = (self.from + index).min(whole);
        let before = self.rows.rows_before(line) - self.rows.rows_before(self.from.min(whole));
        if self.from <= whole && self.from + index > whole {
            before + self.rows(whole - self.from, width)
        } else {
            before
        }
    }

    /// Its line `index`, laid out in rows.
    fn lay_out<'a>(&self, index: usize, width: usize) -> Vec<Line<'a>> {
        let text = self.run.line(self.from + index).unwrap_or_default();
        lead_rows(styled(&shown_text(&text), self.look), OUTPUT_LEAD, width)
    }
}

impl<'a> RunSource<'a> {
    /// Lines of the document and its output, the runway left out.
    pub(super) fn content_len(&self) -> usize {
        self.head.len() + self.body.as_ref().map_or(0, RunBody::len)
    }

    /// Lines in all, the runway's included.
    pub(super) fn len(&self) -> usize {
        self.content_len() + self.runway
    }

    /// The output under the document while line `index` is one of its.
    fn body_at(&self, index: usize) -> Option<&RunBody<'a>> {
        let ends = self.content_len();
        self.body.as_ref().filter(|_| index < ends)
    }

    /// Rows line `index` wraps to, `width` columns wide.
    pub(super) fn rows(&self, index: usize, width: usize) -> usize {
        match self.head.get(index) {
            Some(line) => hang_row_count(line, width),
            None => self
                .body_at(index)
                .map_or(1, |body| body.rows(index - self.head.len(), width)),
        }
    }

    /// Rows of the lines before `first`, `width` columns wide: the head's
    /// counted, the body's from its kept counts, a row each of the
    /// runway's.
    pub(super) fn rows_before(&self, first: usize, width: usize) -> usize {
        let first = first.min(self.len());
        let content = first.min(self.content_len());
        let head = content.min(self.head.len());
        let head_rows: usize = self.head[..head]
            .iter()
            .map(|line| hang_row_count(line, width))
            .sum();
        let body = (self.body.as_ref())
            .filter(|_| content > head)
            .map_or(0, |body| body.rows_before(content - head, width));
        head_rows + body + (first - content)
    }

    /// Rows for lines `first..` that fit in `visible` rows, and how many
    /// lines they came from.
    pub(super) fn visible(
        &self,
        first: usize,
        width: usize,
        visible: usize,
    ) -> (Vec<Line<'a>>, usize) {
        let mut out: Vec<Line<'a>> = Vec::with_capacity(visible);
        let mut shown = 0;
        for index in first..self.len() {
            if out.len() >= visible {
                break;
            }
            let rows = match (self.head.get(index), self.body_at(index)) {
                (Some(line), _) => hang_wrap(line.clone(), width),
                (None, Some(body)) => body.lay_out(index - self.head.len(), width),
                // The runway's
                (None, None) => vec![Line::default()],
            };
            out.extend(rows);
            shown += 1;
        }
        out.truncate(visible);
        (out, shown)
    }
}
