use super::text::{copied, parts};
use super::*;
use crate::chat::hits::SpotKind;
use crate::chat::tests::{hosted, paint, CODE};
use crate::chat::ChatPainter;
use aura_ui_terminal::view::chat::{BlockRole, ChatBlock, CodeView, Element, Span};
use aura_ui_terminal::{App, Message, MessageRole};
use ratatui::text::Line;
use std::sync::Arc;

fn span(text: &str) -> Span {
    Span {
        text: text.to_string(),
        style: aura_ui_terminal::view::chat::SpanStyle::default(),
        link: None,
    }
}

fn block(id: u64, elements: Vec<Element>) -> Arc<ChatBlock> {
    Arc::new(ChatBlock {
        id,
        revision: 1,
        role: BlockRole::Agent,
        elements,
        links: Vec::new(),
        copies: Vec::new(),
        toggles: Vec::new(),
    })
}

/// Two blocks: a paragraph, a list item and code; then steps' rows.
fn doc() -> ChatDoc {
    let code = CodeView {
        language: "rust".to_string(),
        lines: vec![vec![span("fn main() {")], vec![span("}")]],
        copy: Arc::from("fn main() {\n}"),
    };
    let first = block(
        1,
        vec![
            Element::Paragraph(vec![span("Hello "), span("world_wide here")]),
            Element::List {
                marker: "\u{2022}".to_string(),
                depth: 0,
                task: None,
                spans: vec![span("an item")],
            },
            Element::Code(code),
        ],
    );
    let rows = vec![
        Line::from("\u{2713} read a.rs   "),
        Line::from("  12 lines"),
    ];
    let second = block(2, vec![Element::Mono(rows)]);
    ChatDoc {
        blocks: vec![first, second],
    }
}

const fn mark(block: u64, element: usize, part: usize, byte: usize) -> Mark {
    Mark {
        block,
        element,
        part,
        byte,
    }
}

#[test]
fn copying_joins_texts_as_the_chat_shows_them() {
    let doc = doc();
    let all = copied(&doc, mark(1, 0, 0, 0), mark(2, 0, 1, 99));
    assert_eq!(
        all,
        "Hello world_wide here\n\u{2022} an item\nfn main() {\n}\n\n\u{2713} read a.rs\n  12 lines"
    );
    assert_eq!(
        copied(&doc, mark(1, 0, 0, 6), mark(1, 0, 0, 16)),
        "world_wide"
    );
    assert_eq!(
        copied(&doc, mark(1, 2, 1, 3), mark(2, 0, 0, 3)),
        "main() {\n}\n\n\u{2713}"
    );
}

#[test]
fn a_selection_runs_from_its_first_place_whichever_way_it_was_dragged() {
    let doc = doc();
    let mut selection = Selection::new(&doc, mark(2, 0, 0, 4), Unit::Char);
    selection.extend(&doc, mark(1, 1, 1, 3));
    assert_eq!(
        selection.ends(&doc),
        Some((mark(1, 1, 1, 3), mark(2, 0, 0, 4)))
    );
    assert_eq!(
        selection.text(&doc).as_deref(),
        Some("item\nfn main() {\n}\n\n\u{2713} ")
    );
    let gone = ChatDoc {
        blocks: vec![Arc::clone(&doc.blocks[0])],
    };
    assert_eq!(selection.ends(&gone), None, "a block of it is gone");
}

#[test]
fn two_clicks_take_a_word_and_three_the_whole_text() {
    let doc = doc();
    let word = Selection::new(&doc, mark(1, 0, 0, 9), Unit::Word);
    assert_eq!(word.text(&doc).as_deref(), Some("world_wide"));
    let line = Selection::new(&doc, mark(1, 2, 1, 2), Unit::Part);
    assert_eq!(line.text(&doc).as_deref(), Some("fn main() {"));
    let mut words = Selection::new(&doc, mark(1, 0, 0, 1), Unit::Word);
    words.extend(&doc, mark(1, 0, 0, 18));
    assert_eq!(words.text(&doc).as_deref(), Some("Hello world_wide here"));
    let nothing = Selection::new(&doc, mark(1, 0, 0, 3), Unit::Char);
    assert_eq!(nothing.text(&doc), None);
}

#[test]
fn a_word_is_letters_digits_and_underscores_or_one_other_character() {
    let cases = [
        ("one two", 1, (0, 3)),
        ("one two", 3, (3, 4)),
        ("a(b)", 1, (1, 2)),
        ("caf\u{e9} au", 4, (0, 5)),
        ("end", 3, (0, 3)),
        ("", 0, (0, 0)),
    ];
    for (text, byte, want) in cases {
        assert_eq!(word(text, byte), want, "{text:?} at {byte}");
    }
}

#[test]
fn every_text_painted_is_the_text_copying_reads() {
    let mut app = App::new();
    let mut step = Message::activity(
        aura_ui_terminal::Activity::tool("c1", "read_file", "{\"path\":\"a.rs\"}"),
        false,
    );
    step.update_activity(|activity| activity.finish("read"));
    app.add_message(Message::new(MessageRole::User, "read it"));
    app.add_message(Message::new(MessageRole::Assistant, CODE));
    app.add_message(step);
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let doc = &app.chat_view().expect("handed over").doc;
    let mut checked = 0;
    for (id, spots) in painter.painted_spots() {
        let block = doc.blocks.iter().find(|block| block.id == id).unwrap();
        let texts = parts(block);
        for spot in spots {
            let (painted, (element, part)) = match &spot.kind {
                SpotKind::Text { layout, .. } => {
                    (layout.text.as_str(), spot.kind.text_part().unwrap())
                }
                SpotKind::Cells { text, .. } => (text.as_ref(), spot.kind.text_part().unwrap()),
                _ => continue,
            };
            let model = texts
                .iter()
                .find(|text| text.element == element && text.part == part)
                .unwrap_or_else(|| panic!("no text {element}.{part} of block {id}"));
            assert_eq!(model.text, painted, "text {element}.{part} of block {id}");
            checked += 1;
        }
    }
    assert!(checked > 10, "checked {checked} texts");
}

#[test]
fn a_notice_copies_as_it_was_sent_its_label_and_lines_parts() {
    use aura_ui_terminal::view::chat::NoticeView;
    let notice = |label: Option<&str>| {
        Element::Notice(NoticeView {
            label: label.map(span),
            lines: vec![
                vec![span("q1 landed: "), span("aura/a")],
                vec![span("• RUS1")],
            ],
        })
    };
    let doc = ChatDoc {
        blocks: vec![
            block(1, vec![notice(Some("Merge queue"))]),
            block(2, vec![notice(None)]),
        ],
    };
    let shown: Vec<(usize, String)> = (parts(&doc.blocks[0]).into_iter())
        .map(|part| (part.part, part.text))
        .collect();
    assert_eq!(
        shown,
        [
            (0, "Merge queue".to_string()),
            (1, "q1 landed: aura/a".to_string()),
            (2, "\u{2022} RUS1".to_string())
        ]
    );
    assert_eq!(
        copied(&doc, mark(1, 0, 0, 0), mark(2, 0, 2, 99)),
        "Merge queue: q1 landed: aura/a\n\u{2022} RUS1\n\nq1 landed: aura/a\n\u{2022} RUS1"
    );
}
