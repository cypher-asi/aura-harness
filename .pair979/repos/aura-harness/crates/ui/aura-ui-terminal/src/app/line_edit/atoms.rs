//! Atoms: byte ranges of a line that edit as one character. The chat
//! input's `[image N]` and `[file N]` tokens are atoms
//! ([`crate::app::App::input_tokens`]), so one Backspace after a token
//! takes all of it, Left and Right step over it, and nothing is typed
//! or clicked into its middle.
//!
//! Invariant: atoms are sorted, do not overlap, and start and end on
//! char boundaries of the line they were taken from. A position is
//! inside an atom only strictly between its ends; its ends are ordinary
//! cursor positions.

use std::ops::Range;

/// The atom `at` is strictly inside, if any.
fn holding(at: usize, atoms: &[Range<usize>]) -> Option<&Range<usize>> {
    atoms.iter().find(|atom| atom.start < at && at < atom.end)
}

/// Where a move from `from` to `target` stops: `target`, or, when it
/// lands inside an atom, the atom's far edge in the direction of travel,
/// so the move takes the whole atom.
pub(crate) fn snap(target: usize, from: usize, atoms: &[Range<usize>]) -> usize {
    match holding(target, atoms) {
        Some(atom) if target > from => atom.end,
        Some(atom) if target < from => atom.start,
        Some(_) => nearest_edge(target, atoms),
        None => target,
    }
}

/// `at`, or the nearer edge of the atom it is inside: where a click or a
/// move to another row puts the cursor. A tie goes to the end.
pub(crate) fn nearest_edge(at: usize, atoms: &[Range<usize>]) -> usize {
    match holding(at, atoms) {
        Some(atom) if at - atom.start < atom.end - at => atom.start,
        Some(atom) => atom.end,
        None => at,
    }
}

/// `range` grown to take in every atom it cuts, so what is selected and
/// deleted never holds part of one.
pub(crate) fn cover(range: Range<usize>, atoms: &[Range<usize>]) -> Range<usize> {
    let (start, end) = (range.start, range.end);
    atoms
        .iter()
        .filter(|atom| atom.start < end && start < atom.end)
        .fold(range, |range, atom| {
            range.start.min(atom.start)..range.end.max(atom.end)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    /// `say [image 1] more`: the token is bytes 4..13.
    const TOKEN: Range<usize> = 4..13;
    const ATOMS: &[Range<usize>] = std::slice::from_ref(&TOKEN);

    #[test]
    fn a_move_into_an_atom_goes_to_its_far_edge() {
        let cases = [
            // (target, from, stop)
            (12, 13, 4),
            (5, 4, 13),
            (8, 0, 13),
            (8, 20, 4),
            (3, 4, 3),
            (13, 12, 13),
            (4, 13, 4),
            (6, 6, 4),
            (11, 11, 13),
        ];
        for (target, from, stop) in cases {
            assert_eq!(snap(target, from, ATOMS), stop, "{target} from {from}");
        }
    }

    #[test]
    fn a_place_inside_an_atom_goes_to_the_nearer_edge() {
        let cases = [(0, 0), (4, 4), (5, 4), (8, 4), (9, 13), (12, 13), (13, 13)];
        for (at, edge) in cases {
            assert_eq!(nearest_edge(at, ATOMS), edge, "{at}");
        }
    }

    #[test]
    fn a_range_that_cuts_an_atom_takes_all_of_it() {
        let atoms = &[4..13, 20..29];
        let cases = [
            (0..2, 0..2),
            (0..5, 0..13),
            (6..8, 4..13),
            (12..22, 4..29),
            (13..20, 13..20),
            (4..13, 4..13),
            (0..30, 0..30),
        ];
        for (range, covered) in cases {
            assert_eq!(cover(range.clone(), atoms), covered, "{range:?}");
        }
    }

    /// `text` with the cursor at `cursor`, then `key`: the text and the
    /// cursor after it, the atom `say [image 1] more`'s token.
    fn after_key(cursor: usize, code: KeyCode, modifiers: KeyModifiers) -> (String, usize) {
        let (mut text, mut cursor) = ("say [image 1] more".to_string(), cursor);
        let key = KeyEvent::new(code, modifiers);
        super::super::edit_line_around(&mut text, &mut cursor, &mut None, key, ATOMS);
        (text, cursor)
    }

    #[test]
    fn keys_take_an_atom_whole() {
        const NONE: KeyModifiers = KeyModifiers::NONE;
        let cases = [
            (13, KeyCode::Backspace, NONE, "say  more", 4),
            (4, KeyCode::Delete, NONE, "say  more", 4),
            (13, KeyCode::Left, NONE, "say [image 1] more", 4),
            (4, KeyCode::Right, NONE, "say [image 1] more", 13),
            (
                13,
                KeyCode::Left,
                KeyModifiers::CONTROL,
                "say [image 1] more",
                4,
            ),
            (
                4,
                KeyCode::Right,
                KeyModifiers::CONTROL,
                "say [image 1] more",
                13,
            ),
            (
                13,
                KeyCode::Char('w'),
                KeyModifiers::CONTROL,
                "say  more",
                4,
            ),
            (4, KeyCode::Char('d'), KeyModifiers::ALT, "say  more", 4),
            (14, KeyCode::Backspace, NONE, "say [image 1]more", 13),
            (3, KeyCode::Delete, NONE, "say[image 1] more", 3),
            // A cursor left inside the token types at its nearer edge.
            (6, KeyCode::Char('x'), NONE, "say x[image 1] more", 5),
            (11, KeyCode::Char('x'), NONE, "say [image 1]x more", 14),
        ];
        for (cursor, code, modifiers, text, at) in cases {
            assert_eq!(
                after_key(cursor, code, modifiers),
                (text.to_string(), at),
                "{code:?} {modifiers:?} at {cursor}"
            );
        }
    }
}
