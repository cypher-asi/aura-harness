//! What live preview hides. textcat hides Markdown markers even under the
//! caret, and keeps them editable: the editor treats each hidden range as
//! one atomic unit the caret steps over, and shows a widget in place of
//! some (a task's box, a bullet).

use super::{inline_spans, scan, BlockKind};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// What is shown instead of a hidden range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Widget {
    /// A task's box, ticked when done; a click toggles it
    Checkbox {
        /// Whether it is ticked
        checked: bool,
    },
    /// A bullet in place of `-`, `*` or `+`
    Bullet,
    /// A bar in place of `>`
    QuoteBar,
    /// A line across in place of `---`
    Rule,
}

/// A hidden range of the text, and what shows in its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concealed {
    /// The bytes hidden
    pub range: Range<usize>,
    /// What shows instead; nothing when `None`
    pub widget: Option<Widget>,
}

/// The ranges live preview hides in `text`, sorted and apart. Code
/// (fenced or inline) keeps its text; only an inline span's backticks
/// hide.
#[must_use]
pub fn concealed(text: &str) -> Vec<Concealed> {
    let mut out = Vec::new();
    for info in scan(text) {
        let widget = match info.kind {
            BlockKind::Fence | BlockKind::Code | BlockKind::Blank | BlockKind::TableRow => {
                continue;
            }
            BlockKind::Rule => {
                out.push(hide(info.range, Some(Widget::Rule)));
                continue;
            }
            BlockKind::Heading { .. } => None,
            BlockKind::Quote => Some(Widget::QuoteBar),
            BlockKind::ListItem(marker) => match marker.task {
                Some(checked) => Some(Widget::Checkbox { checked }),
                None if marker.number.is_none() => Some(Widget::Bullet),
                None => {
                    push_inline(text, info.marker.end..info.range.end, &mut out);
                    continue;
                }
            },
            BlockKind::Paragraph => None,
        };
        let indent = text[info.marker.clone()].len() - text[info.marker.clone()].trim_start().len();
        let marker = info.marker.start + indent..info.marker.end;
        if !marker.is_empty() {
            out.push(hide(marker, widget));
        }
        push_inline(text, info.marker.end..info.range.end, &mut out);
    }
    out
}

fn push_inline(text: &str, body: Range<usize>, out: &mut Vec<Concealed>) {
    let mut markers: Vec<Range<usize>> = inline_spans(&text[body.clone()], body.start)
        .into_iter()
        .flat_map(|span| span.markers)
        .collect();
    markers.sort_by_key(|range| range.start);
    let mut last_end = body.start;
    for range in markers {
        if range.start >= last_end && !range.is_empty() {
            last_end = range.end;
            out.push(hide(range, None));
        }
    }
}

const fn hide(range: Range<usize>, widget: Option<Widget>) -> Concealed {
    Concealed { range, widget }
}
