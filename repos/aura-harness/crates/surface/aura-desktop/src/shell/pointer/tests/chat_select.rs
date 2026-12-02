//! Selecting and copying the text of the chat the window draws.

use super::native_chat::native;
use super::*;
use crate::chat::select::Mark;
use aura_ui::events::MessageData;
use aura_ui_terminal::view::chat::Element;

const CTRL: ModifiersState = ModifiersState::CONTROL;

/// The place `byte` into the first paragraph of the `nth` block holding
/// one, and that paragraph's text.
fn paragraph(stage: &Stage, nth: usize, byte: usize) -> (Mark, String) {
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    let (block, element, text) = (view.doc.blocks.iter())
        .filter_map(|block| {
            block
                .elements
                .iter()
                .enumerate()
                .find_map(|(index, element)| match element {
                    Element::Paragraph(spans) => {
                        let text: String = spans.iter().map(|span| span.text.as_str()).collect();
                        Some((block.id, index, text))
                    }
                    _ => None,
                })
        })
        .nth(nth)
        .expect("a paragraph");
    let mark = Mark {
        block,
        element,
        part: 0,
        byte: byte.min(text.len()),
    };
    (mark, text)
}

/// The last line of the reply's code block.
fn code_end(stage: &Stage) -> Mark {
    let view = stage.shell.tabs.front().tui.chat_view().unwrap();
    let block = view.doc.blocks.last().unwrap();
    let (element, lines) = (block.elements.iter().enumerate())
        .find_map(|(index, element)| match element {
            Element::Code(code) => Some((index, code.lines.len())),
            _ => None,
        })
        .expect("a code block");
    Mark {
        block: block.id,
        element,
        part: lines,
        byte: "ls -la".len(),
    }
}

fn point(stage: &Stage, mark: Mark) -> Point {
    stage.shell.painter.chat().point_of(mark).expect("painted")
}

fn drag(stage: &mut Stage, from: Mark, to: Mark) {
    let (from, to) = (point(stage, from), point(stage, to));
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(to);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
}

/// What Ctrl+Shift+C, or Ctrl+C with `plain`, put on the clipboard.
fn copy(stage: &mut Stage, plain: bool) -> Vec<Effect> {
    if plain {
        stage.key(CTRL, Press::chord("c", "c", "\u{3}"));
    } else {
        stage.key(CTRL | ModifiersState::SHIFT, Press::chord("c", "C", "C"));
    }
    stage.draw();
    stage.shell.take_effects()
}

#[test]
fn dragging_over_a_reply_copies_its_words() {
    let mut stage = native();
    let (start, text) = paragraph(&stage, 1, 0);
    assert!(text.starts_with("Read the docs"), "{text}");
    let end = Mark {
        byte: text.len(),
        ..start
    };
    drag(&mut stage, start, end);
    assert_eq!(copy(&mut stage, false), [Effect::Copy(text)]);
}

#[test]
fn ctrl_c_copies_a_selection_over_several_messages_and_stops_nothing() {
    let mut stage = native();
    let (start, _) = paragraph(&stage, 0, 0);
    let end = code_end(&stage);
    drag(&mut stage, start, end);
    let effects = copy(&mut stage, true);
    let [Effect::Copy(text)] = effects.as_slice() else {
        panic!("one copy: {effects:?}");
    };
    assert!(text.starts_with("see [image 1]"), "{text}");
    assert!(text.contains("\n\n"), "blocks are parted: {text}");
    assert!(text.ends_with("first.\nls -la"), "{text}");
    assert!(!stage.shell.tabs.front().tui.is_busy());
}

#[test]
fn two_clicks_take_a_word_and_three_the_paragraph() {
    let mut stage = native();
    let (word, text) = paragraph(&stage, 1, 0);
    let mark = Mark {
        byte: text.find("first").expect("a word") + 2,
        ..word
    };
    let at = point(&stage, mark);
    stage.shell.pointer_moved(at);
    for _ in 0..2 {
        stage.shell.button(MouseButton::Left, true, stage.now);
        stage.shell.button(MouseButton::Left, false, stage.now);
    }
    stage.draw();
    assert_eq!(copy(&mut stage, false), [Effect::Copy("first".to_string())]);
    // Later than a double click's wait: a new run of clicks.
    stage.now += Duration::from_secs(1);
    for _ in 0..3 {
        stage.shell.button(MouseButton::Left, true, stage.now);
        stage.shell.button(MouseButton::Left, false, stage.now);
    }
    stage.draw();
    assert_eq!(copy(&mut stage, false), [Effect::Copy(text)]);
}

#[test]
fn a_click_drops_the_selection_and_copies_nothing_more() {
    let mut stage = native();
    let (start, text) = paragraph(&stage, 1, 0);
    drag(
        &mut stage,
        start,
        Mark {
            byte: text.len(),
            ..start
        },
    );
    stage.shell.pointer_moved(point(&stage, start));
    stage
        .shell
        .button(MouseButton::Left, true, stage.now + Duration::from_secs(1));
    stage
        .shell
        .button(MouseButton::Left, false, stage.now + Duration::from_secs(1));
    stage.draw();
    assert!(copy(&mut stage, false).is_empty());
}

#[test]
fn a_drag_held_above_the_chat_scrolls_it_and_keeps_its_start() {
    let mut stage = native();
    let more: Vec<UiCommand> = (0..60)
        .map(|i| {
            let words = format!("more words {i}");
            UiCommand::ShowMessage(MessageData::new(
                aura_ui::events::MessageRole::Assistant,
                &words,
            ))
        })
        .collect();
    let replies = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .unwrap()
        .doc
        .blocks
        .len();
    stage.shell.commands(more);
    stage.draw();
    stage.draw();
    let (start, text) = paragraph(&stage, replies + 59, 0);
    assert_eq!(text, "more words 59");
    let from = point(
        &stage,
        Mark {
            byte: text.len(),
            ..start
        },
    );
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    let (top, _) = stage.shell.painter.chat().body();
    stage.shell.pointer_moved(Point::new(from.x, top - 20.0));
    for _ in 0..8 {
        stage.now += Duration::from_millis(60);
        stage.shell.advance(stage.now);
        stage.draw();
    }
    stage.shell.button(MouseButton::Left, false, stage.now);
    let view = stage.shell.tabs.front().tui.chat_view().unwrap();
    assert!(!view.following, "it scrolled up");
    let effects = copy(&mut stage, false);
    let [Effect::Copy(copied)] = effects.as_slice() else {
        panic!("one copy: {effects:?}");
    };
    assert!(copied.ends_with("more words 59"), "{copied}");
    assert!(copied.lines().count() > 4, "rows came into view: {copied}");
}

#[test]
fn a_press_in_the_grid_drops_the_chats_selection() {
    let mut stage = native();
    let (start, text) = paragraph(&stage, 1, 0);
    drag(
        &mut stage,
        start,
        Mark {
            byte: text.len(),
            ..start
        },
    );
    assert!(stage.shell.chat_selection().is_some());
    let input = (stage.shell.tabs.front().tui.chat_view())
        .and_then(|view| view.input)
        .expect("the input box");
    let at = super::support::cell_point(&stage, input.x + 4, input.y);
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    assert_eq!(stage.shell.chat_selection(), None);
}

#[test]
fn the_selected_text_is_shaded_in_the_accent() {
    let mut stage = native();
    let accent = crate::geom::rgba(stage.shell.palette.accent);
    let shaded = |stage: &mut Stage| {
        stage.shell.dirty = true;
        let scene = stage.shell.frame(stage.now).clone();
        (scene.quads.iter())
            .filter(|quad| quad.color[..3] == accent[..3] && quad.color[3] < 255)
            .count()
    };
    let before = shaded(&mut stage);
    let (start, text) = paragraph(&stage, 1, 0);
    drag(
        &mut stage,
        start,
        Mark {
            byte: text.len(),
            ..start
        },
    );
    assert!(shaded(&mut stage) > before, "a shade under the words");
}

#[test]
fn the_columns_beside_the_scrollbar_drag_it_rather_than_select() {
    let mut stage = native();
    let more: Vec<UiCommand> = (0..60)
        .map(|i| {
            let words = format!("more words {i}");
            UiCommand::ShowMessage(MessageData::new(
                aura_ui::events::MessageRole::Assistant,
                &words,
            ))
        })
        .collect();
    stage.shell.commands(more);
    stage.draw();
    let chat = stage.chat().area;
    let beside = chat.right() - 3;
    let from = super::support::cell_point(&stage, beside, chat.y + chat.height / 2);
    let to = super::support::cell_point(&stage, beside, chat.y + 1);
    let bar = crate::tab_bar::height(&stage.shell.metrics);
    let on_grid = |at: Point| Point::new(at.x, at.y - bar);
    stage.drag(on_grid(from), on_grid(to));
    assert!(
        stage.shell.tabs.front().tui.scroll_offset() > 0,
        "it scrolled"
    );
    assert_eq!(stage.shell.chat_selection(), None, "nothing selected");
}
