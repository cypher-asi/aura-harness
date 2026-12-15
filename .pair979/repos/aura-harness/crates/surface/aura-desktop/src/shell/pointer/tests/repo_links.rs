//! A GitHub repo's `owner/repo` in a reply the window draws is a link as
//! the grid's is: a hand under the pointer, lit, and a click opens the
//! repo's page on GitHub when no workspace holds it.

use super::native_chat::click;
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::{MessageData, MessageRole};

const LINK: &str = "aura-repo:cypher-asi/aura-billing";

/// A reply naming the repo in a code span, its links held.
fn reply_naming_a_repo() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage
        .shell
        .commands([UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            "Billing lives in `cypher-asi/aura-billing` now.",
        ))]);
    stage.shell.tabs.front_mut().tui.hold_opened_links();
    stage.draw();
    stage.draw();
    stage
}

/// The block and link of the repo's link in the chat handed over.
fn repo_link(stage: &Stage) -> (u64, usize) {
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    (view.doc.blocks.iter())
        .find_map(|block| {
            let link = block.links.iter().position(|url| url.as_ref() == LINK)?;
            Some((block.id, link))
        })
        .expect("the repo is a link")
}

#[test]
fn a_repo_in_a_reply_is_a_hand_and_a_click_opens_it_on_github() {
    let mut stage = reply_naming_a_repo();
    let (block, link) = repo_link(&stage);
    let at = (stage.shell.painter.chat())
        .find(|hit| matches!(*hit, ChatHit::Link { block: b, link: l } if (b, l) == (block, link)))
        .expect("painted");
    stage.shell.pointer_moved(at);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    assert_eq!(stage.shell.chat_link_hover(), Some((block, link)));
    click(&mut stage, at);
    assert_eq!(
        stage.shell.tabs.front().tui.opened_links(),
        ["https://github.com/cypher-asi/aura-billing"]
    );
}
