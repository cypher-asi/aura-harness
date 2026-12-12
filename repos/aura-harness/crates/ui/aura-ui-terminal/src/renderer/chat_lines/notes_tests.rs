use super::*;
use crate::app::LayoutNotes;
use crate::components::MessageRole;
use std::fmt::Write as _;

/// `turns` prompts, each answered with a short reply.
fn short_chat(turns: usize) -> VecDeque<Message> {
    let mut chat = VecDeque::new();
    for turn in 0..turns {
        chat.push_back(Message::new(MessageRole::User, &format!("question {turn}")));
        chat.push_back(Message::new(
            MessageRole::Assistant,
            &format!("answer {turn}"),
        ));
    }
    chat
}

/// A reply with a block of `lines` lines of Rust, `seed`'s own so tests
/// running at once highlight different code.
fn code_reply(seed: &str, lines: usize) -> String {
    let mut text = String::from("Here it is:\n\n```rust\n");
    for i in 0..lines {
        let _ = writeln!(text, "let {seed}_{i} = \"{i}\"; /* {seed} */");
    }
    text.push_str("```\n\nThat's all.\n");
    text
}

/// Lay `chat` out `width` columns wide, its turn `live` or not, and take
/// the notes.
fn noted(
    cache: &mut ChatLineCache,
    chat: &VecDeque<Message>,
    width: usize,
    live: bool,
) -> LayoutNotes {
    let open = HashMap::new();
    let groups = GroupState {
        plans: &std::collections::HashMap::new(),
        records: None,
        open: &open,
        expand_all: false,
        turn_live: live,
    };
    let size = (width, Measure::GRID);
    cache.update((chat, &[]), size, &Theme::cyber(), "*", &groups);
    cache.take_notes()
}

#[test]
fn a_layout_notes_what_it_laid_out_and_taking_the_notes_empties_them() {
    let chat = short_chat(3);
    let mut cache = ChatLineCache::default();
    let first = noted(&mut cache, &chat, 60, false);
    assert_eq!(first.updates, 1);
    assert_eq!(first.blocks, 6);
    assert_eq!(first.afresh, 6);
    assert!(first.lines >= 6);
    assert!(!first.threads, "too few blocks to share out");
    assert_eq!(cache.take_notes(), LayoutNotes::default());

    let again = noted(&mut cache, &chat, 60, false);
    assert_eq!(
        (again.updates, again.blocks, again.afresh, again.lines),
        (1, 6, 0, 0)
    );
}

#[test]
fn a_width_change_is_noted_as_a_reflow_that_lays_every_block_out_again() {
    let chat = short_chat(20);
    let mut cache = ChatLineCache::default();
    noted(&mut cache, &chat, 60, false);
    assert!(!noted(&mut cache, &chat, 60, false).reflowed);

    let narrower = noted(&mut cache, &chat, 50, false);
    assert!(narrower.reflowed);
    assert_eq!(narrower.afresh, 40);
    assert!(narrower.threads, "shared out across threads");
}

#[test]
fn once_code_is_highlighted_only_the_blocks_drawn_plain_are_noted_laid_out_again() {
    let mut chat = short_chat(3);
    chat.push_back(Message::new(MessageRole::User, "show me"));
    chat.push_back(Message::new(
        MessageRole::Assistant,
        &code_reply("noted", 200),
    ));
    let mut cache = ChatLineCache::default();
    syntax::highlight_later(true);
    let plain = noted(&mut cache, &chat, 60, false);
    syntax::highlight_later(false);
    assert!(plain.plain_lines >= 200, "{plain:?}");

    syntax::wait_for_colors();
    let colored = noted(&mut cache, &chat, 60, false);
    assert_eq!(colored.afresh, 1, "only the reply with code");
    assert_eq!(colored.plain_lines, 0);
}

#[test]
fn a_code_block_closing_in_a_reply_being_written_is_noted() {
    let text = code_reply("closing", 30);
    let cut = text.rfind("```\n").expect("the closing fence");
    let mut reply = Message::new(MessageRole::Assistant, &text[..cut]);
    reply.set_streaming(true);
    let mut chat: VecDeque<Message> = [Message::new(MessageRole::User, "show me"), reply].into();
    let mut cache = ChatLineCache::default();
    let opened = noted(&mut cache, &chat, 60, true);
    assert_eq!((opened.restarted, opened.closed), (1, 0), "{opened:?}");

    chat[1].append(&text[cut..]);
    let closed = noted(&mut cache, &chat, 60, true);
    assert_eq!(
        (closed.continued, closed.restarted, closed.closed),
        (1, 0, 1)
    );
}
