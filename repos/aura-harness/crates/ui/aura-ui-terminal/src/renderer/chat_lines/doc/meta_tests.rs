//! The turn's footer sits one blank line under the reply in the doc, as
//! it does in the terminal's rows, whatever the reply ends with.

use super::*;
use crate::renderer::chat_lines::{ChatLineCache, GroupState};
use crate::renderer::text::Measure;
use std::collections::{HashMap, VecDeque};

/// What a reply ends with, and the element its last one is drawn as.
const ENDINGS: [(&str, &str); 3] = [
    ("text", "All done."),
    ("list", "Done:\n\n- one\n- two"),
    ("code", "Done:\n\n```rust\nfn main() {}\n```"),
];

/// A prompt and `reply` laid out by the line cache, and the doc of it.
fn laid_out(reply: &str) -> (ChatLineCache, ChatDoc) {
    let theme = Theme::default();
    let open = HashMap::new();
    let plans = HashMap::new();
    let groups = GroupState {
        plans: &plans,
        records: None,
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let mut answer = Message::new(MessageRole::Assistant, reply);
    answer.set_model("claude-sonnet");
    let chat = VecDeque::from([Message::new(MessageRole::User, "finish it"), answer]);
    let mut cache = ChatLineCache::default();
    cache.set_names(crate::renderer::Names::agent("AG1"));
    cache.update((&chat, &[]), (60, Measure::GRID), &theme, "*", &groups);
    let doc = cache.chat_doc((&chat, &[]), &mut DocBuilder::default(), &theme);
    (cache, doc)
}

#[test]
fn the_meta_sits_one_space_under_the_replys_last_element() {
    for (ending, reply) in ENDINGS {
        let (_, doc) = laid_out(reply);
        let elements = doc.blocks.last().expect("the reply").elements.as_slice();
        let [.., last, Element::Space, Element::Meta(meta)] = elements else {
            panic!("{ending}: content, a space, then the meta: {elements:?}");
        };
        assert!(meta.starts_with("claude-sonnet"), "{ending}: {meta}");
        let expected = match ending {
            "text" => matches!(last, Element::Paragraph(_)),
            "list" => matches!(last, Element::List { .. }),
            _ => matches!(last, Element::Code(_)),
        };
        assert!(expected, "{ending} ends the reply: {last:?}");
    }
}

#[test]
fn the_terminal_leaves_one_blank_row_over_the_footer() {
    for (ending, reply) in ENDINGS {
        let (cache, _) = laid_out(reply);
        let block = cache.blocks().last().expect("the reply");
        let rows: Vec<String> = (block.lines.iter())
            .map(|line| line.to_string().trim().to_string())
            .collect();
        let [.., content, gap, footer] = rows.as_slice() else {
            panic!("{ending}: too few rows: {rows:?}");
        };
        assert!(footer.contains("claude-sonnet"), "{ending}: {rows:?}");
        assert!(gap.is_empty(), "{ending}: a gap over the footer: {rows:?}");
        assert!(!content.is_empty(), "{ending}: one gap only: {rows:?}");
    }
}

#[test]
fn a_block_already_ending_in_a_space_gets_no_second_one() {
    let mut elements = vec![Element::Rule, Element::Space];
    push_meta(&mut elements, Some("m".to_string()));
    assert!(matches!(
        elements.as_slice(),
        [Element::Rule, Element::Space, Element::Meta(meta)] if meta == "m"
    ));
}

#[test]
fn no_meta_adds_no_space() {
    let mut elements = vec![Element::Rule];
    push_meta(&mut elements, None);
    assert!(matches!(elements.as_slice(), [Element::Rule]));
}
