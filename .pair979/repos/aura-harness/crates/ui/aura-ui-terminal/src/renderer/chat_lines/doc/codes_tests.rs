//! Agent codes and names in the native chat's prose made secondary
//! terminal-text links.

use super::link_codes;
use crate::app::agent_links::AgentCodes;
use crate::events::AgentSummary;
use crate::renderer::markdown::DocText;
use crate::view::chat::{Element, Span, SpanStyle};
use crate::Theme;
use std::sync::Arc;

fn codes() -> AgentCodes {
    AgentCodes::of(&[AgentSummary {
        id: "a1".to_string(),
        code: Some("RUS207".to_string()),
        name: "rust-engineer #207".to_string(),
        ..AgentSummary::default()
    }])
}

fn code() -> SpanStyle {
    SpanStyle {
        code: true,
        ..SpanStyle::default()
    }
}

fn linked(spans: Vec<Span>) -> (Vec<Span>, Vec<Arc<str>>) {
    let mut text = DocText {
        elements: vec![Element::Paragraph(spans)],
        links: vec![Arc::from("https://x.dev")],
    };
    link_codes(&mut text, &codes(), &Theme::default());
    let Some(Element::Paragraph(spans)) = text.elements.pop() else {
        panic!("a paragraph");
    };
    (spans, text.links)
}

#[test]
fn codes_and_names_are_secondary_terminal_text_links() {
    let theme = Theme::default();
    let (spans, links) = linked(vec![Span::plain(
        "ask RUS207 or rust-engineer #207 now",
        SpanStyle::default(),
    )]);
    let texts: Vec<&str> = spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(
        texts,
        ["ask ", "RUS207", " or ", "rust-engineer #207", " now"]
    );
    for index in [1, 3] {
        let span = &spans[index];
        assert_eq!(span.style.fg, Some(theme.colors.secondary));
        assert!(span.style.code, "terminal face");
        assert_eq!(links[span.link.unwrap()].as_ref(), "aura-agent:a1");
    }
    assert_ne!(spans[1].link, spans[3].link);
    assert!(spans[0].link.is_none() && !spans[0].style.code);
}

#[test]
fn a_name_across_spans_is_one_link() {
    let (spans, links) = linked(vec![
        Span::plain("ask rust-engineer ", SpanStyle::default()),
        Span::plain("#207", code()),
    ]);
    assert_eq!(spans[1].text, "rust-engineer ");
    assert_eq!(spans[1].link, spans[2].link);
    assert_eq!(links.len(), 2);
}

#[test]
fn codes_in_longer_code_and_in_links_stay_plain() {
    let spans = vec![
        Span::plain("notify RUS207", code()),
        Span {
            text: " RUS207".to_string(),
            style: SpanStyle::default(),
            link: Some(0),
        },
    ];
    let (out, links) = linked(spans.clone());
    assert_eq!(out, spans);
    assert_eq!(links.len(), 1);
}

#[test]
fn a_backticked_code_is_linked() {
    let (spans, _) = linked(vec![Span::plain("RUS207", code())]);
    assert!(spans[0].link.is_some());
}
