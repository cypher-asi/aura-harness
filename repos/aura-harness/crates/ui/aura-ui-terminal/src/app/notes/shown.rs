//! The note's editor as drawn when it shows text the note doesn't hold:
//! what an input method composes (`ime`) or what the sidekick's edit
//! will do while it streams (`ghost`). Each is a copy of the editor with
//! that text put in and its own decorations, so wrapping, concealment
//! and the caret behave as for typed text; the note, its undo and its
//! autosave never see it.

use std::ops::Range;
use zui::kit::{Decorations, Span, TextAreaProps, TextAreaState};

/// How a stretch of the shown text is marked over its style: marks the
/// kit's styles can't set, drawn over its cells by the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marking {
    /// Composed by an input method
    Underline,
    /// Taken out by the sidekick's edit
    Strike,
}

/// The editor as drawn ([`super::OpenNote::composed`],
/// [`super::OpenNote::ghosted`]).
pub(crate) struct Shown {
    /// A copy of the editor holding the shown text
    pub(crate) editor: TextAreaState,
    /// Its props: the decorations of the shown text
    pub(crate) props: TextAreaProps,
    /// Stretches of the shown text marked over their style
    pub(crate) marked: Vec<(Range<usize>, Marking)>,
}

impl Shown {
    /// The cells `range` of the shown text covers, each row's `(row,
    /// columns)`, counted from the editor's top-left cell as scrolled.
    pub(crate) fn cells(&mut self, range: &Range<usize>) -> Vec<(usize, Range<usize>)> {
        let caret = self.editor.caret();
        let props = &self.props;
        let at = |editor: &mut TextAreaState, byte: usize| {
            editor.set_selection(byte, byte);
            editor.caret_cell(props)
        };
        let start = at(&mut self.editor, range.start);
        let end = at(&mut self.editor, range.end);
        self.editor.set_selection(caret, caret);
        let (Some((first, from)), Some((last, to))) = (start, end) else {
            return Vec::new();
        };
        let width = self.props.columns.max(1);
        let scroll = self.editor.scroll;
        (first..=last)
            .filter(|row| *row >= scroll)
            .map(|row| {
                let left = if row == first { from } else { 0 };
                let right = if row == last { to } else { width };
                (row - scroll, left..right)
            })
            .filter(|(_, columns)| !columns.is_empty())
            .collect()
    }
}

/// `decorations` with no marker hidden inside `ranges` (text that isn't
/// the note's yet shows as it is) and each range given its class.
pub(crate) fn mark(decorations: &mut Decorations, ranges: &[(Range<usize>, &'static str)]) {
    let meets = |hidden: &Range<usize>| {
        ranges
            .iter()
            .any(|(range, _)| hidden.start < range.end && range.start < hidden.end)
    };
    decorations.hidden.retain(|hidden| !meets(&hidden.range));
    decorations
        .spans
        .extend(ranges.iter().map(|(range, class)| Span {
            range: range.clone(),
            class,
        }));
}
