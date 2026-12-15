//! A notice in the chat the window draws (`docs/design-system.md`,
//! **Notice line**): its label first, its lines hung under its words,
//! and a right click on its short link copying the whole address.

use super::native_chat::native;
use super::*;
use crate::chat::select::Mark;
use aura_ui::events::{MessageData, MessageRole};
use aura_ui_terminal::view::chat::Element;

const URL: &str = "https://claude.ai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e&state=f0e1d2c3";

/// The stage of [`native`] with the sign-in notice after its chat, and
/// the notice's block and element.
fn signing_in() -> (Stage, u64, usize) {
    let mut stage = native();
    let text = format!(
        "Sign-in: Opened in your browser to sign in to Claude:\n{URL}\n\
         Waiting for the browser to finish."
    );
    stage
        .shell
        .commands([UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            &text,
        ))]);
    stage.draw();
    stage.draw();
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    let (block, element) = (view.doc.blocks.iter().rev())
        .find_map(|block| {
            let element = (block.elements.iter())
                .position(|element| matches!(element, Element::Notice(_)))?;
            Some((block.id, element))
        })
        .expect("the notice");
    (stage, block, element)
}

fn at(stage: &Stage, (block, element, part): (u64, usize, usize), byte: usize) -> Point {
    let mark = Mark {
        block,
        element,
        part,
        byte,
    };
    stage.shell.painter.chat().point_of(mark).expect("painted")
}

#[test]
fn a_notice_paints_its_label_first_and_hangs_its_lines_under_its_words() {
    let (stage, block, element) = signing_in();
    let label = at(&stage, (block, element, 0), 0);
    let words = at(&stage, (block, element, 1), 0);
    let link = at(&stage, (block, element, 2), 0);
    let waiting = at(&stage, (block, element, 3), 0);
    assert!(words.x > label.x + 20.0, "{label:?} then {words:?}");
    assert!((label.y - words.y).abs() < 1.0, "on one line");
    for under in [link, waiting] {
        assert!((under.x - words.x).abs() < 1.0, "{under:?} under {words:?}");
        assert!(under.y > words.y);
    }
}

#[test]
fn a_right_click_on_a_notices_short_link_copies_the_whole_address() {
    let (mut stage, block, element) = signing_in();
    let on_link = at(&stage, (block, element, 2), 3);
    stage.shell.pointer_moved(on_link);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
    let item = super::support::cell_of(&stage, " Copy ").expect("the menu is drawn");
    assert!(stage.shell.take_effects().is_empty(), "nothing copied yet");
    super::support::click_at(&mut stage, Position::new(item.x + 1, item.y));
    assert_eq!(stage.shell.take_effects(), [Effect::Copy(URL.to_string())]);
}
