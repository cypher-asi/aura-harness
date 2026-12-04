//! The buttons of QUEUE's documents: what can be done to an entry in its
//! detail (queue it again, run it next, cancel it), and `← QUEUE` back to
//! the list. Each is a small [`Button`] on a line of its own, its label
//! in the column the document's facts and items start in, lit while the
//! pointer is on it. Only the button's own columns take the pointer (see
//! `doc_links`). The queue's own buttons, hold, resume and clear, are
//! icons on the target's row (see `target`).
//!
//! ```text
//!   requeue
//! ```

use super::Marks;
use crate::components::{Button, ButtonContent, Info};
use crate::design::ButtonSize;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// The column a document's facts and items start in (its indent), where
/// a button's label starts too.
pub(super) const ITEM_COLUMN: usize = 2;

/// Add a button showing `content` that opens `url` on a line of its own,
/// lit while the pointer is on it; returns its line.
pub(super) fn add_button(
    info: &mut Info<'_>,
    marks: &mut Marks<'_>,
    (content, url): (ButtonContent, String),
) -> usize {
    let button = Button::new(content, ButtonSize::Small).with_hover(marks.next_hovered());
    let icons = marks.look.icons;
    let lead = ITEM_COLUMN.saturating_sub(ButtonSize::Small.padding());
    let line = Line::from(vec![
        Span::raw(" ".repeat(lead)),
        button.span(marks.theme, icons, Style::default()),
    ]);
    info.verbatim([line]);
    let at = info.line_count().saturating_sub(1);
    marks.links.push((at, url));
    marks.buttons.push(at);
    at
}

/// A button reading `label`.
pub(super) fn label(label: &str) -> ButtonContent {
    ButtonContent::Label(label.to_owned())
}
