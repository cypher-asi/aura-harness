use super::*;

fn found(text: &str) -> Vec<(Sigil, String, String)> {
    mentions(text)
        .into_iter()
        .map(|m| (m.sigil, text[m.range.clone()].to_owned(), m.label))
        .collect()
}

fn want(items: &[(Sigil, &str, &str)]) -> Vec<(Sigil, String, String)> {
    items
        .iter()
        .map(|(s, raw, label)| (*s, (*raw).to_owned(), (*label).to_owned()))
        .collect()
}

#[test]
fn tags_mentions_and_links_are_found() {
    assert_eq!(
        found("#plan for @ana and #[road map] with @[Ana Lopez], see [[work/plan|Plan]]"),
        want(&[
            (Sigil::Hash, "#plan", "plan"),
            (Sigil::At, "@ana", "ana"),
            (Sigil::Hash, "#[road map]", "road map"),
            (Sigil::At, "@[Ana Lopez]", "Ana Lopez"),
            (Sigil::Link, "[[work/plan|Plan]]", "work/plan"),
        ])
    );
}

#[test]
fn words_with_sigils_inside_are_not_mentions() {
    for text in [
        "mail a@b.com",
        "C# and F#",
        "issue#4",
        "# heading",
        "#4",
        "&#123;",
        "`#code` and `@code`",
        "[[]]",
        "#[ ]",
    ] {
        assert!(found(text).is_empty(), "{text:?}: {:?}", found(text));
    }
}

#[test]
fn trailing_punctuation_is_not_part_of_a_label() {
    assert_eq!(
        found("ask @ana. then #topic-, ok"),
        want(&[(Sigil::At, "@ana", "ana"), (Sigil::Hash, "#topic", "topic")])
    );
}

#[test]
fn fenced_code_is_skipped_and_lines_are_counted() {
    let text = "```\n#no @no\n```\n\n#yes";
    let all = mentions(text);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].line, 4);
    assert_eq!(all[0].canonical, "yes");
}

#[test]
fn directives_are_lines_opening_with_a_name_and_colon() {
    let text = "@claude: summarize this\n  @[Code Bot]: lint\nnot @claude: here\n@bad name: x";
    let got: Vec<(String, String, u32)> = directives(text)
        .into_iter()
        .map(|d| (d.canonical, d.text, d.line))
        .collect();
    assert_eq!(
        got,
        [
            ("claude".into(), "summarize this".into(), 0),
            ("code bot".into(), "lint".into(), 1),
        ]
    );
}

#[test]
fn links_fold_to_the_same_file() {
    let a = mentions("[[Plan.md]]");
    let b = mentions("[[ plan ]]");
    assert_eq!(a[0].canonical, b[0].canonical);
}
