use super::*;
use crate::edit::apply_edits;

/// `text` with `|` marking the caret (or two marking a selection), run
/// through `command`, shown the same way.
fn run(text: &str, command: impl Fn(&str, Selection) -> TextChange) -> String {
    let (plain, selection) = parse(text);
    let change = command(&plain, selection);
    let after = apply_edits(&plain, &change.edits).unwrap();
    show(&after, change.selection)
}

fn parse(text: &str) -> (String, Selection) {
    let marks: Vec<usize> = text.match_indices('|').map(|(at, _)| at).collect();
    let plain = text.replace('|', "");
    let selection = match marks.as_slice() {
        [at] => Selection::caret(*at),
        [a, b] => Selection::new(*a, *b - 1),
        _ => panic!("mark the caret with |"),
    };
    (plain, selection)
}

fn show(text: &str, selection: Selection) -> String {
    let range = selection.range();
    let mut out = text.to_owned();
    out.insert(range.end, '|');
    if !selection.is_empty() {
        out.insert(range.start, '|');
    }
    out
}

#[test]
fn enter_continues_lists_and_quotes() {
    for (before, after) in [
        ("- a|", "- a\n- |"),
        ("  * a|", "  * a\n  * |"),
        ("- [x] done|", "- [x] done\n- [ ] |"),
        ("9) nine|", "9) nine\n10) |"),
        ("> said|", "> said\n> |"),
        ("plain|", "plain\n|"),
        ("- a|b", "- a\n- |b"),
        ("|- a", "\n|- a"),
    ] {
        assert_eq!(run(before, enter), after, "{before:?}");
    }
}

#[test]
fn enter_on_an_empty_item_ends_the_list() {
    for (before, after) in [
        ("- a\n- |", "- a\n|"),
        ("1. a\n2. |", "1. a\n|"),
        ("> |", "|"),
    ] {
        assert_eq!(run(before, enter), after, "{before:?}");
    }
}

#[test]
fn enter_in_a_numbered_list_moves_the_later_numbers_up() {
    assert_eq!(
        run("1. a|\n2. b\n   - sub\n3. c\n\n1. other", enter),
        "1. a\n2. |\n3. b\n   - sub\n4. c\n\n1. other"
    );
}

#[test]
fn a_paste_into_a_numbered_list_follows_its_numbers() {
    let paste_items = |text: &str, sel| paste(text, sel, "1. x\n2. y\n   1. deep");
    assert_eq!(
        run("1. a\n2. b\n|", paste_items),
        "1. a\n2. b\n3. x\n4. y\n   1. deep|"
    );
    assert_eq!(run("text\n|", paste_items), "text\n1. x\n2. y\n   1. deep|");
}

#[test]
fn wraps_toggle_on_and_off() {
    for (before, wrap, after) in [
        ("a |b| c", Wrap::Bold, "a **|b|** c"),
        ("a **|b|** c", Wrap::Bold, "a |b| c"),
        ("a |**b**| c", Wrap::Bold, "a |b| c"),
        ("a |b| c", Wrap::Underline, "a <u>|b|</u> c"),
        ("x|", Wrap::Code, "x`|`"),
        ("**|b|**", Wrap::Italic, "***|b|***"),
        ("*|b|*", Wrap::Italic, "|b|"),
    ] {
        assert_eq!(
            run(before, |t, s| toggle_wrap(t, s, wrap)),
            after,
            "{before:?} {wrap:?}"
        );
    }
}

#[test]
fn tasks_toggle_from_anywhere_on_their_line() {
    let text = "- [ ] call\n  1. [x] mail\nplain";
    let tick = toggle_task(text, 3, Selection::caret(0)).unwrap();
    assert_eq!(
        apply_edits(text, &tick.edits).unwrap(),
        "- [x] call\n  1. [x] mail\nplain"
    );
    let untick = toggle_task(text, 20, Selection::caret(0)).unwrap();
    assert_eq!(
        apply_edits(text, &untick.edits).unwrap(),
        "- [ ] call\n  1. [ ] mail\nplain"
    );
    assert!(toggle_task(text, 26, Selection::caret(0)).is_none());
}
