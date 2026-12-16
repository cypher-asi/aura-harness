//! Agent codes and names in prose rows made secondary terminal-text links.

use super::codes::{is_accepted, link_agent_codes};
use super::stream::Laid;
use crate::app::agent_links::AgentCodes;
use crate::app::LinkHit;
use crate::design::{is_terminal_text, terminal_text};
use crate::events::AgentSummary;
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::sync::Arc;

fn codes() -> AgentCodes {
    let agent = |id: &str, code: &str, name: &str| AgentSummary {
        id: id.to_string(),
        code: Some(code.to_string()),
        name: name.to_string(),
        ..AgentSummary::default()
    };
    AgentCodes::of(&[
        agent("a1", "RUS207", "rust-engineer #207"),
        agent("b2", "FEN6", "Frontend"),
    ])
}

fn prose(lines: Vec<Line<'static>>) -> Laid {
    Laid {
        prose: vec![Some(0); lines.len()],
        lines,
        ..Laid::default()
    }
}

fn spans<'a>(line: &'a Line<'_>) -> Vec<(&'a str, Style)> {
    line.spans
        .iter()
        .map(|span| (span.content.as_ref(), span.style))
        .collect()
}

fn links(laid: &Laid) -> Vec<(usize, u16, u16, &str)> {
    laid.links
        .iter()
        .map(|hit| (hit.line, hit.x, hit.width, hit.url.as_ref()))
        .collect()
}

#[test]
fn codes_and_names_become_secondary_terminal_text_links() {
    let theme = Theme::default();
    let base = Style::default().fg(theme.colors.text);
    let mut laid = prose(vec![Line::from(Span::styled(
        "ask RUS207 and @FEN6, rust-engineer #207 now",
        base,
    ))]);
    link_agent_codes(&mut laid, &codes(), (&theme, true));
    let id = terminal_text(&theme, base);
    assert_eq!(
        spans(&laid.lines[0]),
        [
            ("ask ", base),
            ("RUS207", id),
            (" and ", base),
            ("@FEN6", id),
            (", ", base),
            ("rust-engineer #207", id),
            (" now", base),
        ]
    );
    assert_eq!(id.fg, Some(theme.colors.secondary));
    assert_ne!(id.fg, Some(theme.colors.success), "never the accent");
    assert_eq!(
        links(&laid),
        [
            (0, 4, 6, "aura-agent:a1"),
            (0, 15, 5, "aura-agent:b2"),
            (0, 22, 18, "aura-agent:a1"),
        ]
    );
    assert_ne!(laid.links[0].link, laid.links[2].link, "one link per code");

    // Again changes nothing.
    let before = laid.lines.clone();
    link_agent_codes(&mut laid, &codes(), (&theme, true));
    assert_eq!(laid.lines, before);
    assert_eq!(laid.links.len(), 3);
}

#[test]
fn a_proportional_layout_only_takes_the_gray() {
    let theme = Theme::default();
    let base = Style::default().fg(theme.colors.text);
    let mut laid = prose(vec![Line::from(Span::styled("ask RUS207", base))]);
    link_agent_codes(&mut laid, &codes(), (&theme, false));
    let code = laid.lines[0].spans[1].style;
    assert_eq!(code.fg, Some(theme.colors.secondary));
    assert!(!is_terminal_text(code), "its width stays as it wrapped");
    assert_eq!(laid.links.len(), 1);
}

#[test]
fn a_code_inside_longer_terminal_text_links_and_rows_that_are_not_prose_stay_plain() {
    let theme = Theme::default();
    let code = terminal_text(&theme, Style::default());
    let mut laid = prose(vec![
        Line::from(vec![Span::raw("see "), Span::styled("notify RUS207", code)]),
        Line::from(Span::raw("RUS207 in a link")),
        Line::from(Span::raw("RUS207 in a code block")),
    ]);
    laid.links.push(LinkHit {
        line: 1,
        x: 0,
        width: 6,
        link: 0,
        url: Arc::from("https://x.dev"),
    });
    laid.prose[2] = None;
    let before = laid.lines.clone();
    link_agent_codes(&mut laid, &codes(), (&theme, true));
    assert_eq!(laid.links.len(), 1, "{:?}", laid.links);
    assert_eq!(laid.lines, before);
}

#[test]
fn a_backticked_code_and_a_name_over_a_styled_number_are_linked() {
    let theme = Theme::default();
    let code = terminal_text(&theme, Style::default());
    let mut laid = prose(vec![
        Line::from(vec![Span::raw("ask "), Span::styled("RUS207", code)]),
        Line::from(vec![
            Span::raw("ask rust-engineer "),
            Span::styled("#207", code),
            Span::raw("."),
        ]),
    ]);
    link_agent_codes(&mut laid, &codes(), (&theme, true));
    assert_eq!(
        links(&laid),
        [(0, 4, 6, "aura-agent:a1"), (1, 4, 18, "aura-agent:a1")]
    );
    assert_eq!(
        spans(&laid.lines[1]),
        [
            ("ask ", Style::default()),
            ("rust-engineer ", terminal_text(&theme, Style::default())),
            ("#207", code),
            (".", Style::default()),
        ]
    );
}

#[test]
fn terminal_text_running_past_a_range_rejects_it() {
    let range = 4..10;
    assert!(is_accepted(&range, &[(0..4, false), (4..10, true)]));
    assert!(is_accepted(&range, &[(0..12, false)]));
    assert!(is_accepted(
        &range,
        &[(0..6, false), (6..8, true), (8..12, false)]
    ));
    assert!(!is_accepted(&range, &[(0..12, true)]));
    assert!(!is_accepted(&range, &[(0..6, true), (6..12, false)]));
    assert!(!is_accepted(&range, &[(0..4, false), (4..11, true)]));
    assert!(
        is_accepted(&range, &[(0..4, true), (10..12, true)]),
        "beside"
    );
}
