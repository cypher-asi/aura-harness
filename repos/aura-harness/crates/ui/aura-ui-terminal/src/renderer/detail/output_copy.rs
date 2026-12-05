//! The copy button on the `OUTPUT` heading of a merge over the chat
//! (`merge_entry`): `⧉  Copy`, then `✓  Copied` for a moment.
//!
//! The run's output is drawn tidied (`run_output::shown_text`), so a
//! drag over it copies what the screen shows. The button copies the
//! output as it came instead, every line the panel holds with its paths
//! in full. Its text is built only when it is pressed
//! (`App::merge_entry_output_text`): joining a run of thousands of lines
//! each frame would cost more than the frame.
//!
//! The button sits after the heading on its row, two columns after its
//! text; a heading too long for both is cut with `…` to make room.

use crate::app::{CopyKey, CopySpot, HoverTarget};
use crate::components::{truncate_line, CopyButton, CopyVariant};
use crate::design::ButtonSize;
use crate::{App, Theme};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// What the notice says was copied.
const COPIED: &str = "the run's output";
/// Columns between the heading's text and the button.
const GAP: usize = 2;
/// Columns the heading keeps at least; with fewer the button is left out.
const MIN_HEADING: usize = 6;

/// The button as it is now: lit under the pointer, a check just after
/// it copied.
pub(super) fn copy_button(app: &App) -> CopyButton {
    let key = CopyKey::RunOutput;
    CopyButton::new(CopyVariant::Labeled, ButtonSize::Small)
        .with_hover(app.hover() == Some(HoverTarget::CopyButton(key)))
        .with_copied(app.copied_recently(key))
}

/// Put `button` after `heading` in a row `width` wide, cutting the
/// heading to make room. Returns the column the button starts at; `None`
/// when the row is too narrow for it.
pub(super) fn add_button(
    heading: &mut Line<'static>,
    button: CopyButton,
    (width, hosted, theme): (usize, bool, &Theme),
) -> Option<usize> {
    let room = width.checked_sub(button.width() + GAP)?;
    if room < MIN_HEADING {
        return None;
    }
    cut_to(heading, room);
    let column = heading.width() + GAP;
    heading.spans.push(Span::raw(" ".repeat(GAP)));
    heading
        .spans
        .push(button.span(theme, hosted, Style::default()));
    Some(column)
}

/// `line` cut to `room` columns, ending in `…` where it was cut.
fn cut_to(line: &mut Line<'static>, room: usize) {
    if line.width() <= room {
        return;
    }
    let mut used = 0;
    let mut kept = Vec::with_capacity(line.spans.len());
    for span in line.spans.drain(..) {
        let width = span.width();
        if used + width <= room {
            used += width;
            kept.push(span);
            continue;
        }
        let cut = truncate_line(&span.content, room - used);
        if !cut.is_empty() {
            kept.push(Span::styled(cut, span.style));
        }
        break;
    }
    line.spans = kept;
}

/// Record the button drawn over `area`, one row, so a press on it
/// copies the run's output.
pub(super) fn record_button(app: &mut App, area: Rect, button: CopyButton) {
    let drawn = button.text(app.host_icons());
    app.add_copy_button(CopySpot {
        area,
        key: CopyKey::RunOutput,
        text: String::new(),
        what: COPIED,
        drawn,
        released: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading(note: &str) -> Line<'static> {
        Line::from(vec![Span::raw("OUTPUT"), Span::raw(format!("  {note}"))])
    }

    #[test]
    fn the_button_follows_the_heading_and_cuts_a_long_one() {
        let theme = Theme::default();
        let button = CopyButton::new(CopyVariant::Labeled, ButtonSize::Small);
        let mut short = heading("full log /l.log");
        let column = add_button(&mut short, button, (80, false, &theme));
        assert_eq!(column, Some("OUTPUT  full log /l.log".len() + GAP));
        assert!(short.to_string().contains("full log /l.log  "));
        assert!(short.to_string().trim_end().ends_with("Copy"));

        let mut long = heading(&"x".repeat(100));
        let column = add_button(&mut long, button, (40, false, &theme));
        assert_eq!(long.width(), 40, "{long}");
        assert_eq!(column, Some(40 - button.width()));
        assert!(long.to_string().contains('…'), "{long}");

        let mut narrow = heading("note");
        assert_eq!(add_button(&mut narrow, button, (10, false, &theme)), None);
        assert_eq!(narrow.to_string(), "OUTPUT  note", "left as it was");
    }
}
