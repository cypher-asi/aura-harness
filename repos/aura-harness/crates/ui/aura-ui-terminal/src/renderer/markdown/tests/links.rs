use super::*;
use crate::app::LinkHit;

// ============================================================================
// Links a click opens
// ============================================================================

/// The text of each span that links somewhere, with its URL.
fn linked(text: &str) -> Vec<(String, String)> {
    let parsed = parse_linked(text, base(), &theme());
    parsed
        .spans
        .iter()
        .zip(&parsed.links)
        .filter_map(|(span, link)| {
            let url = parsed.urls[(*link)?].to_string();
            Some((span.content.to_string(), url))
        })
        .collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(text, url)| ((*text).to_owned(), (*url).to_owned()))
        .collect()
}

#[test]
fn a_labeled_link_keeps_its_url_on_the_label_and_the_url_after_it() {
    assert_eq!(
        linked("see [the **docs**](https://example.com \"Docs\") now"),
        pairs(&[
            ("the docs", "https://example.com"),
            ("https://example.com", "https://example.com"),
        ])
    );
    let parsed = parse_linked("[a](https://a.dev) [b](https://a.dev)", base(), &theme());
    assert_eq!(parsed.urls.len(), 2, "two links, though to one place");
}

#[test]
fn a_bare_url_in_prose_is_a_link_without_the_punctuation_after_it() {
    let parsed = parse_linked(
        "Open https://x.dev/a, (or https://y.dev).",
        base(),
        &theme(),
    );
    let text: String = parsed.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, "Open https://x.dev/a, (or https://y.dev).");
    assert_eq!(
        linked("Open https://x.dev/a, (or https://y.dev)."),
        pairs(&[
            ("https://x.dev/a", "https://x.dev/a"),
            ("https://y.dev", "https://y.dev"),
        ])
    );
    assert_eq!(
        span_style(&parsed.spans, "https://x.dev/a").fg,
        Some(theme().colors.muted)
    );
    assert_eq!(span_style(&parsed.spans, ", (or ").fg, base().fg);
}

#[test]
fn urls_in_code_and_links_elsewhere_do_not_open() {
    assert!(linked("run `curl https://x.dev` now").is_empty());
    assert!(linked("[notes](file:///etc/passwd) and [lib](src/lib.rs)").is_empty());
    assert!(linked("xhttps://x.dev").is_empty());
    // Inside a link's label a URL is the label, not a second link.
    assert_eq!(
        linked("[see https://b.dev](https://a.dev)"),
        pairs(&[
            ("see https://b.dev", "https://a.dev"),
            ("https://a.dev", "https://a.dev"),
        ])
    );
}

#[test]
fn snake_case_in_a_url_is_not_emphasis() {
    assert_eq!(
        linked("at https://x.dev/a_b_c_d now"),
        pairs(&[("https://x.dev/a_b_c_d", "https://x.dev/a_b_c_d")])
    );
}

#[test]
fn source_ranges_exclude_markup_even_in_styled_labels() {
    let text = "é ![文 **docs**](<https://x.dev/a(b)> \"title\") [#ops](aura-channel:c1)";
    let ranges =
        super::super::source_link_ranges(text, &theme(), &crate::app::AgentCodes::default());
    let parts: Vec<_> = ranges.into_iter().map(|range| &text[range]).collect();
    assert_eq!(
        parts,
        [
            "文 ",
            "docs",
            "https://x.dev/a(b)",
            "#ops",
            "aura-channel:c1"
        ]
    );
}

#[test]
fn source_ranges_follow_inline_and_fence_rules_at_original_byte_offsets() {
    let text = "`curl https://x.dev` [no](file:///tmp/no)\r\n  ```rs\r\nhttps://x.dev\r\n```\r\né https://x.dev, `src/lib.rs`\n```\nhttps://x.dev";
    let start = text.find("https://x.dev,").unwrap();
    let path = text.find("src/lib.rs").unwrap();
    assert_eq!(
        super::super::source_link_ranges(text, &theme(), &crate::app::AgentCodes::default()),
        [
            start..start + "https://x.dev".len(),
            path..path + "src/lib.rs".len()
        ]
    );
}

#[test]
fn source_ranges_match_agents_only_in_eligible_prose() {
    let codes = crate::app::AgentCodes::of(&[crate::events::AgentSummary {
        id: "a1".into(),
        code: Some("RUS401".into()),
        name: "rust-engineer #401".into(),
        ..Default::default()
    }]);
    let text = concat!(
        "\n\r\n![](https://image.dev) []() ![alt](https://img.dev)\n",
        "é **RUS401** rust-engineer #401 and src/RUS401.rs\r\n",
        "`RUS401` [RUS401](file:///invalid) https://x.dev/RUS401, ",
        "[docs](https://x.dev \"RUS401\")\n```\nRUS401\n```",
    );
    let parts: Vec<_> = super::super::source_link_ranges(text, &theme(), &codes)
        .into_iter()
        .map(|r| &text[r])
        .collect();
    assert_eq!(
        parts,
        [
            "https://image.dev",
            "alt",
            "https://img.dev",
            "RUS401",
            "rust-engineer #401",
            "src/RUS401.rs",
            "https://x.dev/RUS401",
            "docs",
            "https://x.dev",
        ]
    );
}

fn hits(text: &str, width: usize) -> (Vec<String>, Vec<LinkHit>) {
    let (rendered, _) = super::super::render_markdown_linked(
        text,
        width,
        (base(), &theme()),
        Measure::GRID,
        Breaks::Lines,
    );
    (texts(&rendered.lines), rendered.links)
}

fn columns(hits: &[LinkHit]) -> Vec<(usize, u16, u16, usize)> {
    hits.iter()
        .map(|hit| (hit.line, hit.x, hit.width, hit.link))
        .collect()
}

#[test]
fn a_wrapped_link_has_a_piece_on_each_row_it_is_on() {
    let (lines, links) = hits("go [one two three](https://x.dev) end", 12);
    assert_eq!(lines, ["go one two", "three", "(https://x.d", "ev) end"]);
    assert_eq!(
        columns(&links),
        [(0, 3, 7, 0), (1, 0, 5, 0), (2, 1, 11, 0), (3, 0, 2, 0)]
    );
    assert!(links.iter().all(|hit| &*hit.url == "https://x.dev"));
}

#[test]
fn links_in_lists_and_quotes_count_their_marker_and_bar() {
    let (lines, links) = hits("- see https://a.dev\n\n> and https://b.dev", 40);
    assert_eq!(lines, ["• see https://a.dev", "", "│ and https://b.dev"]);
    assert_eq!(
        columns(&links),
        [(0, 6, 13, 0), (2, 6, 13, 1)],
        "numbered across the text"
    );
}

#[test]
fn file_paths_in_prose_link_to_their_files() {
    assert_eq!(
        linked("see `repos/x/a.rs` and src/b.rs:7, not aura/x-rus1 or `cargo test`."),
        pairs(&[
            ("repos/x/a.rs", "aura-file:repos/x/a.rs"),
            ("src/b.rs:7", "aura-file:src/b.rs:7"),
        ])
    );
    // A path inside a link keeps the link's own URL.
    assert_eq!(
        linked("[open src/a.rs](https://x.dev/a)"),
        pairs(&[
            ("open src/a.rs", "https://x.dev/a"),
            ("https://x.dev/a", "https://x.dev/a"),
        ])
    );
}

#[test]
fn github_repos_in_prose_and_code_link_to_github() {
    assert_eq!(
        linked(
            "In `cypher-asi/aura-billing`, cypher-asi/z-billing#12 and \
             github.com/cypher-asi/z-billing; src/lib.rs stays a file."
        ),
        pairs(&[
            (
                "cypher-asi/aura-billing",
                "aura-repo:cypher-asi/aura-billing"
            ),
            (
                "cypher-asi/z-billing#12",
                "https://github.com/cypher-asi/z-billing/issues/12"
            ),
            (
                "github.com/cypher-asi/z-billing",
                "https://github.com/cypher-asi/z-billing"
            ),
            ("src/lib.rs", "aura-file:src/lib.rs"),
        ])
    );
    assert!(linked("pick and/or, aura/x-rus1, `feature/queue_ids`, TCP/IP.").is_empty());
    // A markdown link to a repo is checked; its URL follows its label.
    let url = "aura-repo:cypher-asi/aura-billing";
    assert_eq!(
        linked("[billing](aura-repo:cypher-asi/aura-billing) [bad](aura-repo:a/b/c)"),
        pairs(&[("billing", url), (url, url)])
    );
}

#[test]
fn a_channel_mention_shows_its_label_alone_and_links_to_its_channel() {
    let text = "ask [#zode](aura-channel:c1 \"Zode release\"), then #ops";
    let parsed = parse_linked(text, base(), &theme());
    let shown: String = parsed.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(shown, "ask #zode, then #ops", "no URL after the label");
    assert_eq!(linked(text), pairs(&[("#zode", "aura-channel:c1")]));
    assert_eq!(
        span_style(&parsed.spans, "#zode").fg,
        Some(theme().colors.muted)
    );
    assert!(linked("[#x](aura-channel:) [#y](aura-channels:c1)").is_empty());
}

#[test]
fn desktop_styles_only_the_visible_web_address() {
    let theme = theme();
    let url = "HTTPS://example.com/a_b_c?q=1&x=%20#top";
    for input in [
        format!("Read [the guide]({url})."),
        format!("Read the guide ({url})."),
    ] {
        let parsed = super::super::inline::desktop_linked(&input, base(), &theme);
        assert_eq!(
            parsed.spans,
            [
                Span::styled("Read the guide (", base()),
                Span::styled(url, base().fg(theme.colors.muted)),
                Span::styled(").", base()),
            ]
        );
        assert_eq!(parsed.links, [None, Some(0), None]);
        assert_eq!(parsed.urls[0].as_ref(), url);
    }
}
