//! The pointer on a code block of the chat the window draws: its copy
//! button copies the code as written, a sideways wheel or Shift with the
//! wheel scrolls a long line inside the box, a drag of the thumb moves
//! it, and text selected in a scrolled block copies what was selected.

use super::chat_select::drag_copied;
use super::native_chat::{click, spot};
use super::*;
use crate::chat::hits::ChatHit;
use crate::chat::select::Mark;
use aura_ui::events::MessageData;
use aura_ui_terminal::view::chat::Element;
use winit::event::MouseScrollDelta;

/// The code as written: a long line, a tab, and spaces at a line's end.
const CODE: &str =
    "curl -fsSL https://example.com/install/aura/latest/linux/x86_64/aura-installer.sh \
                    --output /tmp/aura-installer.sh --retry 5 --retry-delay 2\n\tindented   \nend";

/// A stage whose chat shows a reply with [`CODE`] in a block.
fn coded() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let reply = format!("Run this:\n\n```sh\n{CODE}\n```");
    stage
        .shell
        .commands([UiCommand::ShowMessage(MessageData::new(
            aura_ui::events::MessageRole::Assistant,
            &reply,
        ))]);
    stage.draw();
    stage.draw();
    stage
}

/// The code block's block and element.
fn code_block(stage: &Stage) -> (u64, usize) {
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    (view.doc.blocks.iter().rev())
        .find_map(|block| {
            (block.elements.iter().enumerate())
                .find_map(|(index, element)| matches!(element, Element::Code(_)).then_some(index))
                .map(|element| (block.id, element))
        })
        .expect("a code block")
}

/// How far the code block is scrolled, as last painted.
fn scrolled(stage: &Stage) -> f32 {
    let (block, element) = code_block(stage);
    let chat = stage.shell.painter.chat();
    chat.code_of(block, element).expect("it scrolls").scroll
}

/// A point inside the code block's box, wherever its lines are
/// scrolled: on its copy button.
fn on_code(stage: &Stage) -> Point {
    spot(stage, |hit| matches!(hit, ChatHit::Copy { .. }))
}

fn turn(stage: &mut Stage, delta: MouseScrollDelta) {
    let at = on_code(stage);
    stage.shell.pointer_moved(at);
    stage.shell.wheel(delta, stage.now);
    stage.draw();
}

#[test]
fn the_copy_button_copies_the_code_as_written() {
    let mut stage = coded();
    let copy = spot(&stage, |hit| matches!(hit, ChatHit::Copy { .. }));
    click(&mut stage, copy);
    stage.draw();
    assert_eq!(stage.shell.take_effects(), [Effect::Copy(CODE.to_string())]);
}

#[test]
fn the_copy_button_under_the_pointer_is_lit() {
    let mut stage = coded();
    let copy = spot(&stage, |hit| matches!(hit, ChatHit::Copy { .. }));
    stage.shell.pointer_moved(copy);
    let (block, element) = code_block(&stage);
    assert_eq!(
        stage.shell.chat_code_hover(),
        Some((block, element, crate::chat::code::CodeControl::Copy))
    );
}

#[test]
fn a_sideways_swipe_scrolls_the_long_line_and_stops_at_its_ends() {
    let mut stage = coded();
    assert_eq!(scrolled(&stage), 0.0);
    turn(
        &mut stage,
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(-40.0, 2.0)),
    );
    assert_eq!(
        scrolled(&stage),
        40.0,
        "the swipe left shows more of the line"
    );
    turn(
        &mut stage,
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(-1.0e6, 0.0)),
    );
    let (block, element) = code_block(&stage);
    let end = stage.shell.painter.chat().code_of(block, element).unwrap();
    assert_eq!(end.scroll, end.overflow, "kept to the end");
    turn(&mut stage, MouseScrollDelta::LineDelta(1.0e3, 0.0));
    assert_eq!(scrolled(&stage), 0.0, "back to the start");
}

#[test]
fn shift_turns_the_wheel_sideways_and_without_it_the_chat_scrolls() {
    let mut stage = coded();
    turn(&mut stage, MouseScrollDelta::LineDelta(0.0, -1.0));
    assert_eq!(scrolled(&stage), 0.0, "an upright turn leaves the code");
    stage.shell.modifiers_changed(ModifiersState::SHIFT);
    turn(&mut stage, MouseScrollDelta::LineDelta(0.0, -1.0));
    stage.shell.modifiers_changed(ModifiersState::empty());
    assert!(scrolled(&stage) > 0.0, "with Shift it scrolls the code");
}

#[test]
fn dragging_the_thumb_scrolls_the_code() {
    let mut stage = coded();
    let thumb = spot(&stage, |hit| matches!(hit, ChatHit::CodeThumb { .. }));
    stage.shell.pointer_moved(thumb);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage
        .shell
        .pointer_moved(Point::new(thumb.x + 30.0, thumb.y));
    stage.draw();
    let (block, element) = code_block(&stage);
    assert_eq!(
        stage.shell.chat_code_hover(),
        Some((block, element, crate::chat::code::CodeControl::Thumb)),
        "lit while dragged"
    );
    stage
        .shell
        .pointer_moved(Point::new(thumb.x + 1.0e5, thumb.y));
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let end = stage.shell.painter.chat().code_of(block, element).unwrap();
    assert_eq!(end.scroll, end.overflow, "dragged to the end");
    assert_eq!(
        stage.shell.take_effects(),
        [],
        "a drag of the thumb copies nothing"
    );
}

#[test]
fn text_selected_in_a_scrolled_block_copies_what_was_selected() {
    let mut stage = coded();
    turn(
        &mut stage,
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(-200.0, 0.0)),
    );
    let (block, element) = code_block(&stage);
    let at = |byte| Mark {
        block,
        element,
        part: 1,
        byte,
    };
    let from = CODE.find("install/").unwrap();
    let to = from + "install/aura".len();
    assert_eq!(
        drag_copied(&mut stage, at(from), at(to)),
        [Effect::Copy("install/aura".to_string())]
    );
}
