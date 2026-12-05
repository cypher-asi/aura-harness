use super::line::*;

/// The texts of the facts `facts` finds in `text`.
fn fact_words(text: &str) -> Vec<&str> {
    facts(text).into_iter().map(|range| &text[range]).collect()
}

#[test]
fn each_kind_is_read_from_its_prefix_and_loses_it() {
    for (content, kind, first) in [
        (
            "Merge queue: q1074 landed: #575 RUS409 aura/x (merge 35407dd5)",
            NoticeKind::MergeQueue,
            "q1074 landed: #575 RUS409 aura/x (merge 35407dd5)",
        ),
        (
            "Local git: main fast-forwarded to 35407dd5 (2 commits from origin) in /repo.",
            NoticeKind::LocalGit,
            "main fast-forwarded to 35407dd5 (2 commits from origin) in /repo.",
        ),
        (
            "Sign-in: Opened in your browser to sign in to Claude:",
            NoticeKind::SignIn,
            "Opened in your browser to sign in to Claude:",
        ),
        (
            "Keyring: The OS keyring is locked.",
            NoticeKind::Keyring,
            "The OS keyring is locked.",
        ),
        (
            "policy: write_file allowed by default",
            NoticeKind::Other,
            "policy: write_file allowed by default",
        ),
    ] {
        let text = NoticeText::of(content);
        assert_eq!(text.kind, kind, "{content}");
        assert_eq!(text.lines, [first], "{content}");
    }
}

#[test]
fn only_known_kinds_have_a_label() {
    assert_eq!(NoticeKind::MergeQueue.label(), Some("Merge queue"));
    assert_eq!(NoticeKind::LocalGit.label(), Some("Local git"));
    assert_eq!(NoticeKind::SignIn.label(), Some("Sign-in"));
    assert_eq!(NoticeKind::Keyring.label(), Some("Keyring"));
    assert_eq!(NoticeKind::Other.label(), None);
    assert_eq!(NoticeKind::Other.prefix(), None);
}

#[test]
fn a_notice_of_several_lines_keeps_them_apart_and_reads_items_as_bullets() {
    let text = NoticeText::of(
        "Members held until you act:\n\n- RUS1: the plan's limit\n  - RUS2: signed out\n",
    );
    assert_eq!(text.kind, NoticeKind::Other);
    assert_eq!(
        text.lines,
        [
            "Members held until you act:",
            "• RUS1: the plan's limit",
            "• RUS2: signed out"
        ]
    );
}

#[test]
fn the_facts_are_ids_prs_codes_branches_paths_and_hashes() {
    let line = "q1077 started testing: #575 RUS409 aura/fix-rus409 on aura-queue-8ca3 \
                (waited 3 min), merge 35407dd5 in /home/n3o/code/aura-harness.";
    assert_eq!(
        fact_words(line),
        [
            "q1077",
            "#575",
            "RUS409",
            "aura/fix-rus409",
            "35407dd5",
            "/home/n3o/code/aura-harness"
        ]
    );
}

#[test]
fn plain_words_numbers_and_web_addresses_are_no_facts() {
    for text in [
        "2 commits from origin",
        "waited 15 h 25 min",
        "the build 1234567 broke",
        "deadbeef is a word",
        "see https://github.com/cypher-asi/aura/pull/575 for q1",
        "A I 1/2",
    ] {
        let found = fact_words(text);
        assert!(
            found
                .iter()
                .all(|fact| !fact.contains("://") && *fact != "1/2"),
            "{text}: {found:?}"
        );
    }
    assert_eq!(
        fact_words("see https://x.dev/q1/aura/x"),
        Vec::<&str>::new()
    );
    assert_eq!(
        fact_words("2 commits, 1234567 and deadbeef"),
        Vec::<&str>::new()
    );
}

#[test]
fn facts_lose_the_punctuation_around_them() {
    assert_eq!(
        fact_words("(merge 1a2b3c4d), `aura/x`; [q1] #2."),
        ["1a2b3c4d", "aura/x", "q1", "#2"]
    );
}

#[test]
fn a_long_url_reads_as_its_host_and_path_cut_short() {
    let login = "https://claude.ai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9\
                 &response_type=code&redirect_uri=https%3A%2F%2Fconsole.anthropic.com";
    assert_eq!(
        short_url(login).as_deref(),
        Some("claude.ai/oauth/authorize…")
    );
    let deep = "https://github.com/cypher-asi/aura-harness/blob/main/docs/design-system.md";
    let short = short_url(deep).unwrap_or_default();
    assert!(short.starts_with("github.com/cypher-asi/"), "{short}");
    assert!(short.ends_with('…'), "{short}");
    assert!(short.chars().count() <= 41, "{short}");
}

#[test]
fn a_short_url_stays_whole() {
    assert_eq!(short_url("https://example.com/limits"), None);
    assert_eq!(
        short_url("https://github.com/cypher-asi/aura/pull/575"),
        None
    );
}
