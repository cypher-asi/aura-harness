use super::*;

fn kinds(text: &str) -> Vec<BlockKind> {
    scan(text).into_iter().map(|info| info.kind).collect()
}

#[test]
fn lines_are_classed() {
    let text = "# Title\n\n- a\n  1. b\n- [x] done\n> quote\n---\n| a | b |\ntext";
    let got = kinds(text);
    assert_eq!(got[0], BlockKind::Heading { level: 1 });
    assert_eq!(got[1], BlockKind::Blank);
    let BlockKind::ListItem(bullet) = got[2] else {
        panic!("{:?}", got[2]);
    };
    assert_eq!(
        (bullet.symbol, bullet.number, bullet.task),
        ('-', None, None)
    );
    let BlockKind::ListItem(numbered) = got[3] else {
        panic!("{:?}", got[3]);
    };
    assert_eq!((numbered.indent, numbered.number), (2, Some(1)));
    let BlockKind::ListItem(task) = got[4] else {
        panic!("{:?}", got[4]);
    };
    assert_eq!(task.task, Some(true));
    assert_eq!(got[5], BlockKind::Quote);
    assert_eq!(got[6], BlockKind::Rule);
    assert_eq!(got[7], BlockKind::TableRow);
    assert_eq!(got[8], BlockKind::Paragraph);
}

#[test]
fn not_quite_markers_are_paragraphs() {
    for line in [
        "#hashtag",
        "-dash",
        "1.5 apples",
        "####### seven",
        "**bold**",
    ] {
        assert_eq!(classify(line).0, BlockKind::Paragraph, "{line}");
    }
}

#[test]
fn markers_cover_what_live_preview_hides() {
    let text = "## Plan\n- [ ] call\n> said";
    let markers: Vec<&str> = scan(text)
        .iter()
        .map(|info| &text[info.marker.clone()])
        .collect();
    assert_eq!(markers, ["## ", "- [ ] ", "> "]);
}

#[test]
fn fenced_code_has_no_markdown() {
    let text = "```rust\n# not a heading\n~~~\n```\nafter";
    assert_eq!(
        kinds(text),
        [
            BlockKind::Fence,
            BlockKind::Code,
            BlockKind::Code,
            BlockKind::Fence,
            BlockKind::Paragraph
        ]
    );
}

#[test]
fn inline_code_spans_pair_runs_of_equal_length() {
    let line = "a `b` c ``d ` e`` `open";
    let spans: Vec<&str> = code_spans(line).into_iter().map(|r| &line[r]).collect();
    assert_eq!(spans, ["`b`", "``d ` e``"]);
}

fn styled(line: &str) -> Vec<(InlineStyle, &str)> {
    inline_spans(line, 0)
        .into_iter()
        .map(|span| (span.style, &line[span.range]))
        .collect()
}

#[test]
fn inline_styles_are_found() {
    assert_eq!(
        styled("**b** *i* <u>u</u> ~~s~~ `c` [t](http://x) [[f]] #tag @ana"),
        [
            (InlineStyle::Bold, "**b**"),
            (InlineStyle::Italic, "*i*"),
            (InlineStyle::Underline, "<u>u</u>"),
            (InlineStyle::Strike, "~~s~~"),
            (InlineStyle::Code, "`c`"),
            (InlineStyle::Link, "[t](http://x)"),
            (InlineStyle::WikiLink, "[[f]]"),
            (InlineStyle::Tag, "#tag"),
            (InlineStyle::Mention, "@ana"),
        ]
    );
}

#[test]
fn emphasis_needs_text_hugging_its_markers() {
    assert!(styled("2 * 3 * 4").is_empty());
    assert!(styled("snake_case_name").is_empty());
    assert!(styled("`**not bold**`")
        .iter()
        .all(|(style, _)| *style == InlineStyle::Code));
}

#[test]
fn live_preview_hides_markers_and_shows_widgets() {
    let text = "# Head\n- [ ] **task**\n1. one\n```\n**code**\n```";
    let hidden: Vec<(&str, Option<Widget>)> = concealed(text)
        .into_iter()
        .map(|c| (&text[c.range], c.widget))
        .collect();
    assert_eq!(
        hidden,
        [
            ("# ", None),
            ("- [ ] ", Some(Widget::Checkbox { checked: false })),
            ("**", None),
            ("**", None),
        ]
    );
}

#[test]
fn hidden_ranges_are_sorted_and_apart() {
    let text = "> **a** *b* [l](u) <u>x</u>\n- `c` [[d]]\n***\n";
    let hidden = concealed(text);
    assert!(hidden
        .windows(2)
        .all(|pair| pair[0].range.end <= pair[1].range.start));
}

#[test]
fn the_outline_lists_headings_without_markers() {
    let text = "# One\ntext\n## **Two** ##\n```\n# no\n```";
    let outline = outline(text);
    let titles: Vec<(u8, &str, u32)> = outline
        .iter()
        .map(|e| (e.level, e.title.as_str(), e.line))
        .collect();
    assert_eq!(titles, [(1, "One", 0), (2, "Two", 2)]);
    assert_eq!(outline[1].offset, 11);
}
