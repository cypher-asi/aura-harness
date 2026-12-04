//! A long composition wraps with the typed text (B3 of
//! `docs/desktop-native-chat-ime.md`): it takes rows of its own inside
//! the box, the caret and the input method's window follow it there,
//! and a cancel gives the rows back.

use super::*;

const WIDE: char = '\u{3042}'; // あ
const NIHONGO: &str = "\u{306b}\u{307b}\u{3093}\u{3054}"; // にほんご

/// The rows of the input as the App wrapped them.
fn rows(stage: &mut Stage) -> Vec<aura_ui_terminal::view::chat::InputRow> {
    draw(stage);
    let hosted = stage.shell.tabs.front().tui.hosted_input().unwrap();
    hosted.rows.clone()
}

/// Wide characters committed until the first row is full, so what comes
/// next starts the second.
fn fill_the_first_row(stage: &mut Stage) {
    let mut buffer = [0; 4];
    let wide: &str = WIDE.encode_utf8(&mut buffer);
    while rows(stage).len() < 2 {
        commit(stage, wide);
    }
    press(stage, NamedKey::Backspace);
    assert_eq!(rows(stage).len(), 1, "one full row");
}

#[test]
fn a_long_composition_at_the_end_of_a_full_row_wraps_inside_the_box() {
    let mut stage = native();
    fill_the_first_row(&mut stage);
    let typed_text = input(&stage);
    let typed_row = painted(&mut stage, 0);
    let long = NIHONGO.repeat(6);
    preedit(&mut stage, &long, Some(long.len()));

    let wrapped = rows(&mut stage);
    assert!(wrapped.len() >= 2, "rows of its own: {}", wrapped.len());
    let composed: String = (wrapped.iter())
        .filter_map(|row| {
            row.composing
                .clone()
                .map(|bytes| row.text()[bytes].to_string())
        })
        .collect();
    assert_eq!(composed, long, "all of it, across the rows");
    let painter = stage.shell.painter.chat().input();
    assert_eq!(painter.rows(), wrapped.len(), "each row painted");
    let right = row(&stage, 0)[2];
    assert!(
        painter.widest_text() <= right + 0.5,
        "no text past the box's edge: {} > {right}",
        painter.widest_text()
    );
    for (index, row) in wrapped.iter().enumerate() {
        let painter = stage.shell.painter.chat().input();
        assert_eq!(
            painter.row_composing(index),
            row.composing,
            "row {index} shaded"
        );
    }
    let last = wrapped.len() - 1;
    let (at, _) = area(&mut stage);
    assert!(inside(row(&stage, last), at), "the caret on the last row");
    assert_eq!(input(&stage), typed_text, "nothing typed");

    // Cancelled: the rows as they were.
    ime(&mut stage, Ime::Preedit(String::new(), None));
    assert_eq!(rows(&mut stage).len(), 1);
    assert_eq!(painted(&mut stage, 0), typed_row);
}

#[test]
fn a_composition_mid_text_wraps_and_commits_where_it_was() {
    let mut stage = native();
    typed(&mut stage, "ab");
    press(&mut stage, NamedKey::ArrowLeft);
    let long = NIHONGO.repeat(40);
    preedit(&mut stage, &long, Some(0));
    let wrapped = rows(&mut stage);
    assert!(wrapped.len() >= 2, "{} rows", wrapped.len());
    assert!(wrapped[0].text().starts_with('a'));
    assert!(wrapped.last().unwrap().text().ends_with('b'));
    // The caret at the composition's start: on the first row.
    let hosted = stage.shell.tabs.front().tui.hosted_input().unwrap().clone();
    assert_eq!(hosted.caret, Some((0, 1)));
    for row in &wrapped[1..] {
        assert_eq!(row.start, 1, "composed chars aren't typed ones");
    }
    commit(&mut stage, "\u{65e5}");
    assert_eq!(input(&stage), "a\u{65e5}b");
    assert_eq!(rows(&mut stage).len(), 1);
}
