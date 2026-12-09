use super::*;
use crate::component::Content;
use crate::event::{Key as KeyPress, KeyCode, Modifiers};
use crate::geom::{Point, Rect};
use crate::Theme;
use std::time::Instant;

/// 10 columns by 4 rows, a column and a row a unit.
const BOUNDS: Rect = Rect::new(0.0, 0.0, 10.0, 4.0);

fn props() -> TextAreaProps {
    TextAreaProps::new("note", 10, 4)
}

fn feed(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    event: &Event,
) -> Option<TextAreaMessage> {
    let theme = Theme::default();
    let cx = Cx::new(Instant::now(), BOUNDS, &theme);
    TextArea::update(props, state, event, &cx)
}

fn focused(text: &str) -> TextAreaState {
    let mut state = TextAreaState::with_text(text);
    feed(&props(), &mut state, &Event::Focus(true));
    state
}

fn press(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    code: KeyCode,
    modifiers: Modifiers,
) -> Option<TextAreaMessage> {
    feed(props, state, &Event::Key(KeyPress { code, modifiers }))
}

fn key(state: &mut TextAreaState, code: KeyCode) -> Option<TextAreaMessage> {
    press(&props(), state, code, Modifiers::default())
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    meta: false,
};

const CTRL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: false,
    meta: false,
};

fn typed(state: &mut TextAreaState, text: &str) {
    feed(&props(), state, &Event::Text(text.into()));
}

/// Props hiding `## ` at 0..3 and a task box at `- [ ] ` of line 2.
fn hiding(text_props: TextAreaProps) -> TextAreaProps {
    TextAreaProps {
        decorations: Decorations {
            hidden: vec![
                Hidden {
                    range: 0..3,
                    widget: None,
                },
                Hidden {
                    range: 6..12,
                    widget: Some(Widget {
                        id: 7,
                        text: "☐ ".into(),
                        class: "task",
                    }),
                },
            ],
            spans: vec![Span {
                range: 3..5,
                class: "heading",
            }],
        },
        ..text_props
    }
}

#[test]
fn typing_edits_multi_byte_text_and_tells_the_owner() {
    let mut state = focused("");
    typed(&mut state, "hé🦀");
    assert_eq!(state.text(), "hé🦀");
    key(&mut state, KeyCode::Left);
    assert_eq!(state.caret(), 3);
    let sent = key(&mut state, KeyCode::Backspace);
    assert_eq!(state.text(), "h🦀");
    let Some(TextAreaMessage::Edited(tx)) = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(
        tx.edits,
        [Edit {
            range: 1..3,
            insert: String::new()
        }]
    );
    key(&mut state, KeyCode::Enter);
    assert_eq!(state.text(), "h\n🦀");
}

#[test]
fn the_caret_steps_over_hidden_ranges_whole() {
    let props = hiding(props());
    let mut state = TextAreaState::with_text("## Hi\n- [ ] task");
    feed(&props, &mut state, &Event::Focus(true));
    press(&props, &mut state, KeyCode::Right, Modifiers::default());
    assert_eq!(state.caret(), 3, "over `## `");
    state.set_selection(6, 6);
    press(&props, &mut state, KeyCode::Right, Modifiers::default());
    assert_eq!(state.caret(), 12, "over the task box");
    press(&props, &mut state, KeyCode::Left, SHIFT);
    assert_eq!(state.selection(), 6..12);
    state.set_selection(12, 12);
    press(&props, &mut state, KeyCode::Backspace, Modifiers::default());
    assert_eq!(
        state.text(),
        "## Hi\ntask",
        "a hidden range is deleted whole"
    );
}

#[test]
fn a_click_on_a_widget_says_which() {
    let props = hiding(props());
    let mut state = TextAreaState::with_text("## Hi\n- [ ] task");
    let at = Point::new(0.5, 1.5);
    let sent = feed(
        &props,
        &mut state,
        &Event::PointerDown {
            at,
            button: crate::event::Button::Primary,
        },
    );
    assert_eq!(sent, Some(TextAreaMessage::WidgetClicked(7)));
    let at = Point::new(3.2, 1.5);
    feed(
        &props,
        &mut state,
        &Event::PointerDown {
            at,
            button: crate::event::Button::Primary,
        },
    );
    assert_eq!(state.caret(), 13, "two widget columns, then `t`");
}

#[test]
fn transactions_apply_or_are_refused_whole() {
    let mut state = TextAreaState::with_text("abc");
    let tx = |range, insert: &str, at| Transaction {
        edits: vec![Edit {
            range,
            insert: insert.into(),
        }],
        anchor: at,
        head: at,
    };
    assert!(state.apply(&tx(1..2, "X", 2), Origin::Command));
    assert_eq!(state.text(), "aXc");
    assert!(!state.apply(&tx(2..9, "", 0), Origin::Command));
    assert_eq!(state.text(), "aXc");
}

#[test]
fn typing_undoes_as_one_step_and_commands_as_their_own() {
    let mut state = focused("");
    typed(&mut state, "a");
    typed(&mut state, "b");
    typed(&mut state, "c");
    key(&mut state, KeyCode::Enter);
    typed(&mut state, "d");
    assert_eq!(state.text(), "abc\nd");
    press(&props(), &mut state, KeyCode::Char('z'), CTRL);
    assert_eq!(state.text(), "abc\n");
    press(&props(), &mut state, KeyCode::Char('z'), CTRL);
    assert_eq!(state.text(), "abc");
    press(&props(), &mut state, KeyCode::Char('z'), CTRL);
    assert_eq!((state.text(), state.caret()), ("", 0));
    let sent = press(&props(), &mut state, KeyCode::Char('y'), CTRL);
    assert!(matches!(sent, Some(TextAreaMessage::Edited(_))));
    assert_eq!((state.text(), state.caret()), ("abc", 3));
}

#[test]
fn a_remote_change_keeps_the_caret_where_it_was_in_the_text() {
    let mut state = TextAreaState::with_text("hello world");
    state.set_selection(6, 6);
    let tx = Transaction {
        edits: vec![Edit {
            range: 0..0,
            insert: ">> ".into(),
        }],
        anchor: 0,
        head: 0,
    };
    assert!(state.apply(&tx, Origin::Remote));
    assert_eq!(state.caret(), 9);
    assert_eq!(state.undo().map(|tx| tx.edits.len()), Some(1));
    assert_eq!(state.text(), "hello world");
}

#[test]
fn rows_wrap_at_the_columns_and_wide_chars_take_two() {
    let mut wide = props();
    wide.columns = 4;
    wide.char_width = |c| if c == '世' || c == '界' { 2 } else { 1 };
    let state = TextAreaState::with_text("abcdef\n世界x");
    let rows: Vec<(usize, Range<usize>, bool)> = state
        .rows(&wide)
        .into_iter()
        .map(|r| (r.line, r.range, r.first_in_line))
        .collect();
    assert_eq!(
        rows,
        [
            (0, 0..4, true),
            (0, 4..6, false),
            (1, 7..13, true),
            (1, 13..14, false)
        ]
    );
}

#[test]
fn up_and_down_keep_the_column_across_rows() {
    let mut narrow = props();
    narrow.columns = 5;
    let mut state = TextAreaState::with_text("abcdefgh\nxy\nlonger line");
    feed(&narrow, &mut state, &Event::Focus(true));
    state.set_selection(3, 3);
    let down =
        |state: &mut TextAreaState| press(&narrow, state, KeyCode::Down, Modifiers::default());
    down(&mut state);
    assert_eq!(state.caret(), 8, "the wrapped row is shorter: its end");
    down(&mut state);
    assert_eq!(state.caret(), 11, "xy's end");
    down(&mut state);
    assert_eq!(state.caret(), 15, "back at column 3");
}

#[test]
fn offsets_and_cells_round_trip() {
    let props = hiding(props());
    let state = TextAreaState::with_text("## Hi\n- [ ] task");
    for at in [3, 4, 5, 12, 14, 16] {
        let mut state = state.clone();
        state.set_selection(at, at);
        let (row, column) = state.caret_cell(&props).unwrap();
        assert_eq!(state.offset_at(&props, row, column), at, "{at}");
    }
    assert_eq!(
        state.offset_at(&props, 0, 0),
        3,
        "never inside `## `... its end at column 0 is its start"
    );
}

#[test]
fn the_view_scrolls_to_the_caret_and_builds_only_the_rows_shown() {
    let text: String = (0..100).map(|n| format!("line {n}\n")).collect();
    let mut state = focused(&text);
    state.set_selection(text.len(), text.len());
    state.scroll_to_caret(&props());
    assert_eq!(state.scroll, 97);
    let node = TextArea::view(
        &props(),
        &state,
        &ViewCx::new(Instant::now(), &Theme::default()),
    );
    assert_eq!(node.children.len(), 4);
    assert!(node.children.iter().all(|row| row.classes.contains(&LINE)));
    assert!(node.children[3]
        .children
        .iter()
        .any(|n| n.classes.contains(&CARET)));
}

#[test]
fn the_view_styles_spans_selection_matches_and_widgets() {
    let props = hiding(props());
    let mut state = focused("## Hi\n- [ ] task");
    state.find("task");
    state.set_selection(3, 4);
    let node = TextArea::view(
        &props,
        &state,
        &ViewCx::new(Instant::now(), &Theme::default()),
    );
    let runs: Vec<(String, Vec<&str>)> = node
        .children
        .iter()
        .flat_map(|row| row.children.iter())
        .filter_map(|n| match &n.content {
            Content::Text(text) => Some((text.clone(), n.classes.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        runs,
        [
            ("H".to_owned(), vec!["heading", SELECTION]),
            ("i".to_owned(), vec!["heading", CARET]),
            ("☐ ".to_owned(), vec!["task", WIDGET]),
            ("task".to_owned(), vec![FIND_MATCH]),
        ]
    );
}

#[test]
fn find_selects_each_match_in_turn() {
    let mut state = TextAreaState::with_text("Plan the plan");
    assert_eq!(state.find("PLAN"), 2);
    assert!(state.find_next(true));
    assert_eq!(state.selection(), 0..4);
    assert!(state.find_next(true));
    assert_eq!(state.selection(), 9..13);
    state.clear_find();
    assert!(!state.find_next(true));
}

#[test]
fn a_read_only_area_moves_and_selects_but_never_edits() {
    let mut read_only = props();
    read_only.read_only = true;
    let mut state = TextAreaState::with_text("abc");
    feed(&read_only, &mut state, &Event::Focus(true));
    assert_eq!(feed(&read_only, &mut state, &Event::Text("x".into())), None);
    press(
        &read_only,
        &mut state,
        KeyCode::Backspace,
        Modifiers::default(),
    );
    press(&read_only, &mut state, KeyCode::End, SHIFT);
    assert_eq!((state.text(), state.selection()), ("abc", 0..3));
}
