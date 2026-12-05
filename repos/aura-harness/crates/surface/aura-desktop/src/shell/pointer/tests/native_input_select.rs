//! Selecting the text of the input box the window draws with the
//! pointer: a drag, double and triple clicks, Shift with a click, a drag
//! held below the box, and the text menu a right click opens.

use super::native_chat::native;
use super::*;

const SHIFT: ModifiersState = ModifiersState::SHIFT;

/// A point on painted row `row` of the input where a press puts the
/// cursor before character `chars` of what is typed.
fn before(stage: &Stage, row: usize, chars: usize) -> Point {
    let input = stage.shell.painter.chat().input();
    let [x0, y0, x1, y1] = input.row(row).expect("a row painted");
    let y = (y0 + y1) / 2.0;
    let mut x = x0;
    while x < x1 {
        if input.char_at(Point::new(x, y)) == Some(chars) {
            return Point::new(x, y);
        }
        x += 0.5;
    }
    panic!("no place before character {chars} on row {row}");
}

fn press(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
}

fn release(stage: &mut Stage) {
    stage.shell.button(MouseButton::Left, false, stage.now);
}

fn click(stage: &mut Stage, at: Point) {
    press(stage, at);
    release(stage);
}

fn selected(stage: &Stage) -> Option<String> {
    let tui = &stage.shell.tabs.front().tui;
    let input = tui.hosted_input()?;
    let row = input.rows.first()?;
    row.selected
        .clone()
        .map(|bytes| row.text()[bytes].to_string())
}

fn typed(text: &str) -> Stage {
    let mut stage = native();
    stage.type_text(text);
    stage.draw();
    stage
}

#[test]
fn a_drag_across_the_text_selects_it_and_typing_replaces_it() {
    let mut stage = typed("hello world");
    let (from, to) = (before(&stage, 0, 0), before(&stage, 0, 5));
    press(&mut stage, from);
    stage.shell.pointer_moved(to);
    release(&mut stage);
    stage.draw();
    assert_eq!(selected(&stage).as_deref(), Some("hello"));
    stage.type_text("bye");
    assert_eq!(stage.shell.tabs.front().tui.input(), "bye world");
}

#[test]
fn a_double_click_takes_a_word_and_a_triple_click_the_field() {
    let mut stage = typed("hello world");
    let on = before(&stage, 0, 8);
    click(&mut stage, on);
    click(&mut stage, on);
    stage.draw();
    assert_eq!(selected(&stage).as_deref(), Some("world"));
    click(&mut stage, on);
    stage.draw();
    assert_eq!(selected(&stage).as_deref(), Some("hello world"));
}

#[test]
fn presses_far_apart_in_time_count_from_one() {
    let mut stage = typed("hello world");
    let on = before(&stage, 0, 8);
    click(&mut stage, on);
    stage.now += aura_ui_terminal::DOUBLE_CLICK * 2;
    click(&mut stage, on);
    stage.draw();
    assert_eq!(selected(&stage), None, "two single clicks");
}

#[test]
fn shift_with_a_click_selects_from_the_cursor() {
    let mut stage = typed("hello world");
    let (start, end) = (before(&stage, 0, 2), before(&stage, 0, 9));
    click(&mut stage, start);
    stage.now += aura_ui_terminal::DOUBLE_CLICK * 2;
    stage.shell.modifiers_changed(SHIFT);
    click(&mut stage, end);
    stage.shell.modifiers_changed(ModifiersState::empty());
    stage.draw();
    assert_eq!(selected(&stage).as_deref(), Some("llo wor"));
}

#[test]
fn a_drag_held_below_the_box_keeps_selecting_on_ticks() {
    let mut stage = native();
    for line in 0..20 {
        if line > 0 {
            stage.key(SHIFT, Press::of(NamedKey::Enter));
        }
        stage.type_text(&format!("l{line:02}"));
    }
    stage.draw();
    let input = stage.shell.painter.chat().input();
    let rows = input.rows();
    let [_, _, _, bottom] = input.row(rows - 1).expect("rows painted");
    let shown = stage
        .shell
        .tabs
        .front()
        .tui
        .hosted_input()
        .expect("handed over");
    let first = shown.rows[0].start;
    assert!(first > 0, "the box shows the draft's end");
    let from = before(&stage, 0, first);
    press(&mut stage, from);
    stage.shell.pointer_moved(Point::new(from.x, bottom + 40.0));
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.selection_scrolling(), "held past the bottom");
    assert_eq!(tui.input_selection(), None, "nothing selected yet");
    stage.pass(Duration::from_millis(100));
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.input_selection().is_some(), "a row taken");
    release(&mut stage);
    assert!(!stage.shell.tabs.front().tui.selection_scrolling());
}

#[test]
fn a_right_click_on_the_text_opens_the_text_menu() {
    let mut stage = typed("hello world");
    let on = before(&stage, 0, 3);
    stage.shell.pointer_moved(on);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
    let text = stage.shell.text();
    for item in ["Cut", "Copy", "Paste", "Select all"] {
        assert!(text.contains(item), "{item}: {text}");
    }
}
