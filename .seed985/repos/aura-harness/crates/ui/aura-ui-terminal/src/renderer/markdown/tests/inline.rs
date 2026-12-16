use super::*;

// ============================================================================
// Inline
// ============================================================================

#[test]
fn inline_bold_italic_strike_and_code() {
    let spans = parse_inline(
        "a **bold** *it* _em_ ***both*** ~~gone~~ `x * y`",
        base(),
        &theme(),
    );
    let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, "a bold it em both gone x * y");
    assert!(spans.iter().all(|span| !has(span.style, Modifier::BOLD)));
    assert!(has(span_style(&spans, "it"), Modifier::ITALIC));
    assert!(has(span_style(&spans, "em"), Modifier::ITALIC));
    let both = span_style(&spans, "both");
    assert!(!has(both, Modifier::BOLD) && has(both, Modifier::ITALIC));
    assert!(has(span_style(&spans, "gone"), Modifier::CROSSED_OUT));
    let code = span_style(&spans, "x * y");
    assert_eq!(
        code.fg,
        Some(theme().colors.secondary),
        "secondary terminal text"
    );
    assert_eq!(code.bg, Some(theme().colors.surface), "the code box's gray");
    assert!(crate::design::is_terminal_text(code));
}

#[test]
fn inline_nested_emphasis() {
    let spans = parse_inline("**bold *both* bold**", base(), &theme());
    let both = span_style(&spans, "both");
    assert!(!has(both, Modifier::BOLD) && has(both, Modifier::ITALIC));
    assert!(!has(span_style(&spans, "bold "), Modifier::ITALIC));
}

#[test]
fn inline_leaves_non_emphasis_literal() {
    for text in [
        "snake_case_name and __init__ma",
        "2 * 3 * 4",
        "*args, **kwargs",
        "**unclosed",
        "~approx 5",
        "price \\*not italic\\*",
    ] {
        let spans = parse_inline(text, base(), &theme());
        let rendered: String = spans.iter().map(|s| s.content.as_ref()).collect();
        let expected = text.replace("\\*", "*");
        assert_eq!(rendered, expected, "{text}");
        assert!(
            spans.iter().all(|s| s.style == base()),
            "{text} got styled: {spans:?}"
        );
    }
}

#[test]
fn inline_emphasis_markers_inside_code_are_literal() {
    let spans = parse_inline("**use `a**b` here**", base(), &theme());
    let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, "use a**b here");
    assert!(!has(span_style(&spans, "use "), Modifier::BOLD));
}

#[test]
fn inline_links_show_label_and_url() {
    let spans = parse_inline(
        "see [the docs](https://example.com \"Docs\") or <https://a.io>",
        base(),
        &theme(),
    );
    let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, "see the docs (https://example.com) or https://a.io");
    // Gray, and underlined only under the pointer (see the chat).
    for link in ["the docs", "https://a.io"] {
        let style = span_style(&spans, link);
        assert_eq!(style.fg, Some(theme().colors.muted), "{link}");
        assert!(!has(style, Modifier::UNDERLINED), "{link}");
    }
}

#[test]
fn inline_link_with_url_as_label_shows_url_once() {
    let spans = parse_inline("[https://x.dev](https://x.dev)", base(), &theme());
    let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, "https://x.dev");
}

#[test]
fn identifiers_in_prose_are_secondary_terminal_text() {
    let theme = theme();
    let spans = parse_inline(
        "*edit* src/lib.rs at 6f1c3aa for q1061, or [see docs/x.md](https://x.dev) and `cargo test`",
        base(),
        &theme,
    );
    let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(
        text,
        "edit src/lib.rs at 6f1c3aa for q1061, or see docs/x.md (https://x.dev) and cargo test"
    );
    for identifier in ["src/lib.rs", "6f1c3aa", "q1061", "cargo test"] {
        let style = span_style(&spans, identifier);
        assert_eq!(style.fg, Some(theme.colors.secondary), "{identifier}");
        assert!(crate::design::is_terminal_text(style), "{identifier}");
    }
    for identifier in ["src/lib.rs", "6f1c3aa", "q1061"] {
        let style = span_style(&spans, identifier);
        assert_eq!(style.bg, None, "{identifier}: identifiers have no shade");
    }
    assert_eq!(
        span_style(&spans, "cargo test").bg,
        Some(theme.colors.surface),
        "inline code is on the code box's gray"
    );
    assert_eq!(span_style(&spans, " at "), base(), "prose keeps its style");
    assert_eq!(span_style(&spans, ", or "), base());
    let label = span_style(&spans, "see docs/x.md");
    assert!(
        !crate::design::is_terminal_text(label),
        "a link's label stays"
    );
}

#[test]
fn identifiers_in_table_cells_stay_as_written() {
    let theme = theme();
    let spans = super::super::inline::parse_cell("src/lib.rs", base(), &theme);
    assert_eq!(span_style(&spans, "src/lib.rs"), base());
}
