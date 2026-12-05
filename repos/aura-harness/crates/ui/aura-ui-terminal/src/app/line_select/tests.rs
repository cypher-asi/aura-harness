//! The selection's keys, units, drags and click counts.

use super::*;

const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;
const NONE: KeyModifiers = KeyModifiers::NONE;

/// `text` all selected, then `key`: the text, the cursor and whether
/// a selection is left.
fn after(text: &str, code: KeyCode, modifiers: KeyModifiers) -> (String, usize, bool) {
    let (mut text, mut cursor, mut selection) = (text.to_string(), 0, None);
    let ctrl_a = KeyEvent::new(KeyCode::Char('a'), CTRL);
    edit_selected(&mut text, &mut cursor, &mut selection, ctrl_a, &[]);
    let key = KeyEvent::new(code, modifiers);
    if edit_selected(&mut text, &mut cursor, &mut selection, key, &[]).is_none() {
        assert!(selection.is_none(), "a key that passes drops the selection");
    }
    let left = selected(&text, cursor, selection.as_ref()).is_some();
    (text, cursor, left)
}

#[test]
fn ctrl_a_and_super_a_select_the_whole_line() {
    for modifiers in [CTRL, KeyModifiers::SUPER, CTRL | KeyModifiers::SHIFT] {
        let (mut text, mut cursor, mut selection) = ("héllo".to_string(), 1, None);
        let key = KeyEvent::new(KeyCode::Char('a'), modifiers);
        let edit = edit_selected(&mut text, &mut cursor, &mut selection, key, &[]);
        assert_eq!(edit, Some(LineEdit::Moved), "{modifiers:?}");
        assert_eq!(cursor, text.len());
        assert_eq!(selected(&text, cursor, selection.as_ref()), Some(0..6));
    }
}

#[test]
fn an_empty_line_selects_nothing() {
    let (text, _, left) = after("", KeyCode::Left, NONE);
    assert_eq!((text.as_str(), left), ("", false));
}

#[test]
fn keys_on_a_selection() {
    let cases = [
        (KeyCode::Char('x'), NONE, "x", 1),
        (KeyCode::Char('é'), NONE, "é", 2),
        (KeyCode::Backspace, NONE, "", 0),
        (KeyCode::Delete, NONE, "", 0),
        (KeyCode::Backspace, CTRL, "", 0),
        (KeyCode::Delete, ALT, "", 0),
        (KeyCode::Char('w'), CTRL, "", 0),
        (KeyCode::Char('h'), CTRL, "", 0),
        (KeyCode::Char('u'), CTRL, "", 0),
        (KeyCode::Char('k'), CTRL, "", 0),
        (KeyCode::Char('d'), ALT, "", 0),
        (KeyCode::Left, NONE, "one two", 0),
        (KeyCode::Right, NONE, "one two", 7),
    ];
    for (code, modifiers, text, cursor) in cases {
        assert_eq!(
            after("one two", code, modifiers),
            (text.to_string(), cursor, false),
            "{code:?} {modifiers:?}"
        );
    }
}

#[test]
fn other_keys_pass_on_and_drop_the_selection() {
    for (code, modifiers) in [
        (KeyCode::Up, NONE),
        (KeyCode::Left, CTRL),
        (KeyCode::Home, NONE),
        (KeyCode::Char('c'), CTRL),
    ] {
        let (mut text, mut cursor) = ("abc".to_string(), 3);
        let mut selection = Some(LineSelection::all(&text));
        let key = KeyEvent::new(code, modifiers);
        assert_eq!(
            edit_selected(&mut text, &mut cursor, &mut selection, key, &[]),
            None
        );
        assert_eq!((text.as_str(), cursor, selection), ("abc", 3, None));
    }
}

#[test]
fn a_stale_selection_counts_as_none() {
    let selection = LineSelection::all("abc");
    assert_eq!(selection.range("abc", 3), Some(0..3));
    assert_eq!(selection.range("abc", 1), None, "the cursor moved");
    assert_eq!(selection.range("abcd", 3), None, "the text grew");
    let (mut text, mut cursor, mut held) = ("abcd".to_string(), 3, Some(selection));
    let key = KeyEvent::new(KeyCode::Char('x'), NONE);
    assert_eq!(
        edit_selected(&mut text, &mut cursor, &mut held, key, &[]),
        None
    );
    assert_eq!(held, None);
}

mod units_and_clicks {
    use super::super::clicks::{ClickCounter, DOUBLE_CLICK};
    use super::super::units::{extend, unit_at, SelectUnit};
    use std::ops::Range;
    use std::time::{Duration, Instant};

    const TEXT: &str = "hello, wörld  foo_bar";
    /// The chip of `say [image 1] more`.
    const CHIP: Range<usize> = 4..13;

    /// `TEXT`'s word under each byte a press lands on.
    #[test]
    fn a_double_click_takes_the_run_it_lands_on() {
        let cases: [(usize, Range<usize>); 9] = [
            (0, 0..5),
            (3, 0..5),
            // At a word's end the word wins over the comma after it.
            (5, 0..5),
            (6, 6..7),
            (7, 7..13),
            (13, 7..13),
            (14, 13..15),
            (15, 15..22),
            (22, 15..22),
        ];
        for (at, word) in cases {
            assert_eq!(unit_at(TEXT, at, SelectUnit::Word, &[]), word, "at {at}");
        }
    }

    #[test]
    fn symbols_and_blanks_are_runs_of_their_own() {
        let text = "src/main.rs  --x";
        assert_eq!(unit_at(text, 3, SelectUnit::Word, &[]), 0..3, "src");
        assert_eq!(unit_at(text, 13, SelectUnit::Word, &[]), 13..15, "--");
        assert_eq!(
            unit_at(text, 12, SelectUnit::Word, &[]),
            11..13,
            "the blanks"
        );
        assert_eq!(
            unit_at("a\n\nb", 2, SelectUnit::Word, &[]),
            2..2,
            "an empty line"
        );
    }

    #[test]
    fn a_word_on_a_chip_takes_the_whole_chip() {
        let text = "say [image 1] more";
        let atoms = std::slice::from_ref(&CHIP);
        assert_eq!(unit_at(text, 6, SelectUnit::Word, atoms), 4..13);
        assert_eq!(unit_at(text, 7, SelectUnit::Char, atoms), 4..13);
        assert_eq!(unit_at(text, 15, SelectUnit::Word, atoms), 14..18);
    }

    #[test]
    fn a_triple_click_takes_the_line_or_the_whole_field() {
        let text = "one two\nthree\n\nfour";
        let cases = [
            (0, 0..7),
            (5, 0..7),
            (7, 0..7),
            (8, 8..13),
            (14, 14..14),
            (17, 15..19),
        ];
        for (at, line) in cases {
            assert_eq!(unit_at(text, at, SelectUnit::Line, &[]), line, "at {at}");
        }
        assert_eq!(unit_at(TEXT, 9, SelectUnit::Line, &[]), 0..TEXT.len());
    }

    #[test]
    fn clicks_in_a_row_pick_the_unit_and_a_fourth_starts_over() {
        let units = [0, 1, 2, 3, 4, 5, 6].map(SelectUnit::of_clicks);
        use SelectUnit::{Char, Line, Word};
        assert_eq!(units, [Char, Char, Word, Line, Char, Word, Line]);
    }

    #[test]
    fn a_drag_grows_by_the_unit_it_started_with() {
        // (anchor, to, unit, (fixed end, cursor))
        let cases = [
            (3..3, 10, SelectUnit::Char, (3, 10)),
            (10..10, 3, SelectUnit::Char, (10, 3)),
            (3..3, 3, SelectUnit::Char, (3, 3)),
            // Forward, the word whose last character was crossed.
            (0..5, 9, SelectUnit::Word, (0, 13)),
            (0..5, 7, SelectUnit::Word, (0, 7)),
            (0..5, 3, SelectUnit::Word, (0, 5)),
            // Back, the word whose first character was crossed.
            (15..22, 9, SelectUnit::Word, (22, 7)),
            (15..22, 13, SelectUnit::Word, (22, 13)),
            (15..22, 16, SelectUnit::Word, (15, 22)),
        ];
        for (anchor, to, unit, ends) in cases {
            assert_eq!(
                extend(TEXT, &anchor, to, unit, &[]),
                ends,
                "{anchor:?} to {to} by {unit:?}"
            );
        }
    }

    #[test]
    fn a_drag_by_lines_takes_whole_lines() {
        let text = "one\ntwo\nthree";
        assert_eq!(extend(text, &(4..7), 9, SelectUnit::Line, &[]), (4, 13));
        assert_eq!(extend(text, &(4..7), 8, SelectUnit::Line, &[]), (4, 13));
        assert_eq!(extend(text, &(4..7), 1, SelectUnit::Line, &[]), (7, 0));
    }

    #[test]
    fn a_drag_into_a_chip_takes_all_of_it() {
        let text = "say [image 1] more";
        let atoms = std::slice::from_ref(&CHIP);
        assert_eq!(extend(text, &(0..0), 7, SelectUnit::Char, atoms), (0, 13));
        assert_eq!(extend(text, &(18..18), 7, SelectUnit::Char, atoms), (18, 4));
    }

    #[test]
    fn presses_close_in_time_and_place_count_up_and_wrap() {
        let start = Instant::now();
        let mut clicks = ClickCounter::default();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(clicks.press(at(0), (10.0, 10.0), 4.0), 1);
        assert_eq!(clicks.press(at(200), (12.0, 9.0), 4.0), 2);
        assert_eq!(clicks.press(at(400), (12.0, 9.0), 4.0), 3);
        assert_eq!(
            clicks.press(at(500), (12.0, 9.0), 4.0),
            1,
            "a fourth starts over"
        );
        let late = 500 + u64::try_from(DOUBLE_CLICK.as_millis()).unwrap() + 1;
        assert_eq!(clicks.press(at(late), (12.0, 9.0), 4.0), 1, "too late");
        assert_eq!(clicks.press(at(late + 10), (30.0, 9.0), 4.0), 1, "too far");
        clicks.reset();
        assert_eq!(clicks.press(at(late + 20), (30.0, 9.0), 4.0), 1, "reset");
    }
}
