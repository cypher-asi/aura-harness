//! Where the input's image tokens were drawn, for the terminal to open
//! the image a click on one lands on. A front end that draws the text
//! itself finds its tokens in its own pixels, so this is the terminal's
//! only.

use crate::app::InputRows;
use ratatui::layout::Rect;
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

/// Where the text's rows go: the first shown row's top left.
pub(super) struct Origin {
    pub(super) x: u16,
    pub(super) y: u16,
}

/// The cells of each token of `text`, by its chars and label, on the
/// rows `shown` of the text wrapped at `starts` (the char each row
/// starts at). A token wrapped across two rows gets cells on each.
pub(super) fn token_cells(
    text: &str,
    (starts, shown): (&[usize], InputRows),
    origin: &Origin,
    tokens: &[(Range<usize>, usize)],
) -> Vec<(Rect, usize)> {
    let widths: Vec<usize> = text.chars().map(|c| c.width().unwrap_or(0)).collect();
    let columns = |chars: Range<usize>| widths.get(chars).map_or(0, |w| w.iter().sum::<usize>());
    let last = (shown.top + shown.visible).min(starts.len());
    let mut cells = Vec::new();
    for (index, row) in (shown.top..last).enumerate() {
        let from = starts.get(row).copied().unwrap_or(0);
        let to = starts.get(row + 1).copied().unwrap_or(widths.len());
        for (token, label) in tokens {
            let (start, end) = (token.start.max(from), token.end.min(to));
            if start >= end {
                continue;
            }
            let cell = Rect {
                x: origin.x + to_u16(columns(from..start)),
                y: origin.y + to_u16(index),
                width: to_u16(columns(start..end)),
                height: 1,
            };
            cells.push((cell, *label));
        }
    }
    cells
}

fn to_u16(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(top: usize, visible: usize, total: usize) -> InputRows {
        InputRows {
            top,
            total,
            visible,
        }
    }

    #[test]
    fn a_token_on_one_row_is_its_cells() {
        let origin = Origin { x: 4, y: 10 };
        let cells = token_cells(
            "see [image 1] now",
            (&[0], shown(0, 1, 1)),
            &origin,
            &[(4..13, 1)],
        );
        assert_eq!(cells, [(Rect::new(8, 10, 9, 1), 1)]);
    }

    #[test]
    fn a_wrapped_token_has_cells_on_each_row() {
        // "ab [ima" / "ge 2] z": rows start at chars 0 and 7.
        let origin = Origin { x: 0, y: 0 };
        let text = "ab [image 2] z";
        let cells = token_cells(text, (&[0, 7], shown(0, 2, 2)), &origin, &[(3..12, 2)]);
        assert_eq!(
            cells,
            [(Rect::new(3, 0, 4, 1), 2), (Rect::new(0, 1, 5, 1), 2)]
        );
    }

    #[test]
    fn rows_scrolled_away_have_no_cells_and_wide_chars_count_twice() {
        let origin = Origin { x: 0, y: 5 };
        let text = "[image 1]\n\u{4e2d}[image 2]";
        let starts = [0, 10];
        let tokens = [(0..9, 1), (11..20, 2)];
        let cells = token_cells(text, (&starts, shown(1, 1, 2)), &origin, &tokens);
        assert_eq!(cells, [(Rect::new(2, 5, 9, 1), 2)]);
    }
}
