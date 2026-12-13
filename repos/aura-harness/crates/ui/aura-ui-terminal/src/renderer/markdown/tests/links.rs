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
    assert!(linked("[notes](file://other/etc/passwd) and [lib](src/lib.rs)").is_empty());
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
            "In `cypher-asi/aura-billing`, cypher-asi/old-billing#12 and \
             github.com/cypher-asi/old-billing; src/lib.rs stays a file."
        ),
        pairs(&[
            (
                "cypher-asi/aura-billing",
                "aura-repo:cypher-asi/aura-billing"
            ),
            (
                "cypher-asi/old-billing#12",
                "https://github.com/cypher-asi/old-billing/issues/12"
            ),
            (
                "github.com/cypher-asi/old-billing",
                "https://github.com/cypher-asi/old-billing"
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
fn a_link_to_stored_media_opens_only_when_it_names_one_file() {
    let url = "aura-media:1764590000000-a1b2c3/my%20clip.mp4";
    assert_eq!(
        linked(&format!(
            "watch [my clip.mp4]({url}) or [bad](aura-media:x/../a.mp4)"
        )),
        pairs(&[("my clip.mp4", url)])
    );
}

#[test]
fn file_addresses_preserve_the_label_and_decode_only_the_workspace_target() {
    let target = "aura-file:/tmp/a b(1).png";
    let url = "file:///tmp/a%20b(1).png";
    assert_eq!(
        linked(&format!("Review ({url}), now.")),
        pairs(&[(url, target)])
    );
    for dest in [
        url,
        "file:///tmp/a b(1).png",
        "FILE://localhost/tmp/a b(1).png",
    ] {
        assert_eq!(
            linked(&format!("[preview](<{dest}> \"Title\")")),
            pairs(&[("preview", target), (dest, target)])
        );
    }
    let url = "file:///tmp/%C3%A9%2520%23.txt";
    assert_eq!(linked(url), pairs(&[(url, "aura-file:/tmp/é%20#.txt")]));
}

#[test]
fn malformed_and_nonlocal_file_links_have_no_click_target() {
    for path in [
        "host/tmp/x",
        "//host/share",
        "/%2Fhost/share",
        "/%2e%2e/x",
        "/x%00",
        "/%ff",
        "/bad%",
        "/%5Cx",
        "/x%3Fin=COO1",
        "/x?query",
        "/a#b",
    ] {
        let url = format!("file://{path}");
        assert!(linked(&url).is_empty(), "{url}");
        assert!(linked(&format!("[open]({url})")).is_empty(), "{url}");
    }
}

#[test]
fn workspace_media_is_not_presented_as_portable_chat_media() {
    for input in [
        "[Preview](renders/render.png)",
        "![Clip](/tmp/render.mp4)",
        "`out/scene.glb`",
        "renders/render.png",
        "file:///tmp/render.png",
        "[clip](aura-file:out/movie.mov)",
    ] {
        let (lines, links) = hits(input, 120);
        assert_eq!(
            lines.join(" ").matches("(local only)").count(),
            1,
            "{input}: {lines:?}"
        );
        assert!(links.iter().all(|hit| hit.url.starts_with("aura-file:")));
        assert!(linked(input)
            .iter()
            .all(|(label, _)| !label.contains("local only")));
    }
    for input in [
        "[render.png](aura-media:1764590000000-a1b2c3/render.png)",
        "[renders/render.png](https://example.org/render.png)",
        "`src/lib.rs`",
        "`convert source.png out.png`",
        "[docs](docs/start.md)",
    ] {
        assert!(
            !hits(input, 120).0.join(" ").contains("local only"),
            "{input}"
        );
    }
}
