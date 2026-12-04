//! Matching the rows before a click with the rows after it, by what they
//! say, in order, so a row both frames have is drawn moving from the one
//! place to the other.

use crate::paint;
use ratatui::buffer::Cell;
use std::borrow::Cow;
use std::ops::Range;

/// What each row of `rows` says, inside `columns`.
pub(super) fn keys(
    cells: &[Cell],
    cols: u16,
    lists: &[paint::PanelList],
    columns: &Range<usize>,
    rows: Range<u16>,
) -> Vec<String> {
    rows.map(|y| row_key(&visual(cells, cols, lists, y), columns))
        .collect()
}

/// Row `y` as it was painted: the grid's, with the hosted lists' own
/// cells in the columns they left blank on it.
pub(super) fn visual<'a>(
    cells: &'a [Cell],
    cols: u16,
    lists: &[paint::PanelList],
    y: u16,
) -> Cow<'a, [Cell]> {
    let width = usize::from(cols);
    let start = usize::from(y).saturating_mul(width);
    paint::panels::shown_row(lists, y, cells.get(start..start + width).unwrap_or(&[]))
}

/// The text of `row` inside `columns`, with one mark standing in for
/// whatever frame a spinner was on, and another for a fold chevron
/// whichever way it points, so neither looks like the row changed.
pub(super) fn row_key(row: &[Cell], columns: &Range<usize>) -> String {
    let mut key = String::new();
    for x in columns.clone() {
        let Some(cell) = row.get(x) else {
            continue;
        };
        let symbol = cell.symbol();
        if spinner(symbol) {
            key.push('\u{FFFC}');
        } else if chevron(symbol) {
            key.push('▸');
        } else {
            key.push_str(symbol);
        }
    }
    key.trim_end().to_string()
}

/// Whether `symbol` is a spinner or a held spinner mark rather than text.
pub(in crate::shell::pointer) fn spinner(symbol: &str) -> bool {
    matches!(symbol, "\u{FDD0}" | "\u{FDD1}" | "\u{FDD2}")
        || symbol
            .chars()
            .any(|c| ('\u{2800}'..='\u{28FF}').contains(&c))
}

/// Whether `symbol` is a fold chevron of either face, pointing either way
/// or part way round.
fn chevron(symbol: &str) -> bool {
    let mut chars = symbol.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if crate::shapes::is_chevron(c))
}

/// For each row of `new`, the row of `old` it was: as many rows that read
/// the same as can be paired in order, with the marker's row `from` of
/// `old` paired with its row `to` of `new`. Rows are counted from the
/// first that moves.
pub(super) fn align(old: &[String], new: &[String], from: u16, to: u16) -> Vec<Option<u16>> {
    let mut was = vec![None; new.len()];
    let (from, to) = (usize::from(from), usize::from(to));
    if from >= old.len() || to >= new.len() {
        return was;
    }
    pair(&old[..from], &new[..to], (0, 0), &mut was);
    was[to] = u16::try_from(from).ok();
    pair(
        &old[from + 1..],
        &new[to + 1..],
        (from + 1, to + 1),
        &mut was,
    );
    was
}

/// Pair as many rows of `old` with rows of `new` that read the same as can
/// be, in order. `old` starts at row `at.0`, `new` at row `at.1`.
fn pair(old: &[String], new: &[String], at: (usize, usize), was: &mut [Option<u16>]) {
    let width = new.len() + 1;
    // How many rows `old[i..]` and `new[j..]` have in common, at
    // `i * width + j`.
    let mut common = vec![0_u16; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            was[at.1 + j] = u16::try_from(at.0 + i).ok();
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let (without_old, without_new) = (common[(i + 1) * width + j], common[i * width + j + 1]);
        // Of two ways to pair as many, the one that leaves the blank row to
        // pair: a list opening puts its rows in ahead of the blank ones it
        // pushes out, and closing takes them out ahead of the blank ones it
        // pulls in.
        if without_old > without_new || (without_old == without_new && !old[i].is_empty()) {
            i += 1;
        } else {
            j += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::align;

    fn rows(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_string()).collect()
    }

    #[test]
    fn a_list_opening_under_its_header_pairs_the_rows_it_pushed_down() {
        let closed = rows(&["▸ header", "next", "after", "", ""]);
        let open = rows(&["▸ header", "child", "more", "next", "after"]);
        assert_eq!(
            align(&closed, &open, 0, 0),
            [Some(0), None, None, Some(1), Some(2)]
        );
        assert_eq!(
            align(&open, &closed, 0, 0),
            [Some(0), Some(3), Some(4), None, None],
            "closing, the rows under it come back up"
        );
    }

    #[test]
    fn a_list_growing_up_into_the_chat_pairs_the_rows_it_pushed_up() {
        let closed = rows(&["gone", "chat", "▸ header", "input", "footer"]);
        let open = rows(&["chat", "▸ header", "child", "input", "footer"]);
        assert_eq!(
            align(&closed, &open, 2, 1),
            [Some(1), Some(2), None, Some(3), Some(4)]
        );
        assert_eq!(
            align(&open, &closed, 1, 2),
            [None, Some(0), Some(1), Some(3), Some(4)],
            "closing, the chat comes back down"
        );
    }

    #[test]
    fn a_list_with_blank_rows_under_it_pushes_them_out_instead_of_writing_over_one() {
        let closed = rows(&["▸ a0", "", "", "", "+ New"]);
        let open = rows(&["▸ a0", "a1", "", "", "+ New"]);
        assert_eq!(
            align(&closed, &open, 0, 0),
            [Some(0), None, Some(1), Some(2), Some(4)],
            "a1 comes in under a0, and the blank rows slide down"
        );
        assert_eq!(
            align(&open, &closed, 0, 0),
            [Some(0), Some(2), Some(3), None, Some(4)],
            "a1 goes, and the blank rows slide up"
        );
    }

    #[test]
    fn the_marker_rows_pair_even_when_they_read_differently() {
        let before = rows(&["a", "▸ 2 done", "b"]);
        let after = rows(&["a", "▸ done", "c", "b"]);
        assert_eq!(
            align(&before, &after, 1, 1),
            [Some(0), Some(1), None, Some(2)]
        );
    }
}
