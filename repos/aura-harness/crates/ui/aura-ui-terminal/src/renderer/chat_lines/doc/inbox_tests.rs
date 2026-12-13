use super::super::{BlockSource, DocBuilder};
use crate::app::agent_links::AgentCodes;
use crate::components::{Message, MessageRole};
use crate::inbox::{header, InboxKind};
use crate::view::chat::{BlockRole, ChatBlock, Element, Span};
use crate::Theme;
use std::sync::Arc;

const SUBJECT: &str = "Check the Vercel deploy after the website moved to apps/web \
                       and the old Next config was dropped";

fn reply(open: bool) -> Message {
    let header = header(InboxKind::Reply, "9", "ENG19", "engineer", SUBJECT);
    let text = format!(
        "{header}\n\nThe deploy is **green**.\n\nNothing else.\n\
         <task_report todo_id=\"t1\" ok=\"true\" pushed=\"\"/>"
    );
    let mut message = Message::new(MessageRole::User, &text);
    message.set_expanded(open);
    message
}

fn built(message: &Message) -> Arc<ChatBlock> {
    let members = [message];
    let source = BlockSource {
        id: message.version().0,
        revision: 1,
        members: &members,
        header: None,
        header_rows: 0,
        meta: None,
        rows: &[],
        copies: &[],
        toggles: &[],
        plan_open: false,
        plan_steps: None,
        author: None,
    };
    let mut builder = DocBuilder::default();
    let doc = builder.build([source], &Theme::default(), &AgentCodes::default());
    Arc::clone(&doc.blocks[0])
}

fn text(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

#[test]
fn a_closed_inbox_message_is_one_headline_of_the_agents_with_the_code_set_apart() {
    let block = built(&reply(false));
    assert_eq!(block.role, BlockRole::Agent);
    let [Element::Inbox { open, spans }] = block.elements.as_slice() else {
        panic!("one headline: {:#?}", block.elements);
    };
    assert!(!open);
    assert_eq!(text(spans), format!("ENG19 replied: {SUBJECT}"));
    let theme = Theme::default();
    let code = &spans[0];
    assert_eq!(code.text, "ENG19");
    assert!(code.style.code, "the terminal face");
    assert_eq!(code.style.fg, Some(theme.colors.secondary));
    assert!(spans[1..].iter().all(|span| !span.style.code));
    assert_eq!(spans[1].style.fg, Some(theme.colors.muted));
    assert_eq!(spans[2].style.fg, Some(theme.colors.text));
    assert!(block.copies.is_empty());
}

#[test]
fn an_open_inbox_message_shows_its_body_as_paragraphs_without_the_model_lines() {
    let block = built(&reply(true));
    assert_eq!(block.role, BlockRole::Agent);
    let Some(Element::Inbox { open: true, .. }) = block.elements.first() else {
        panic!("its headline first, open: {:#?}", block.elements);
    };
    let paragraphs: Vec<String> = (block.elements.iter())
        .filter_map(|element| match element {
            Element::Paragraph(spans) => Some(text(spans)),
            _ => None,
        })
        .collect();
    assert_eq!(paragraphs, ["The deploy is green.", "Nothing else."]);
    assert!(
        !(block.elements.iter()).any(|element| matches!(element, Element::Mono(_))),
        "{:#?}",
        block.elements
    );
}
