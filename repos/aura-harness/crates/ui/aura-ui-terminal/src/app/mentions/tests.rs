use super::channels::channel_matches;
use super::index::{rank, subsequence_span};
use super::*;
use crate::events::ChannelSummary;
use std::fs;

fn candidate(path: &str) -> MentionCandidate {
    MentionCandidate {
        path: path.to_string(),
        is_dir: path.ends_with('/'),
        member: None,
        channel: None,
    }
}

fn ranked(paths: &[&str], query: &str) -> Vec<String> {
    let entries: Vec<_> = paths.iter().map(|p| candidate(p)).collect();
    rank(&entries, query).into_iter().map(|c| c.path).collect()
}

#[test]
fn prefix_matches_beat_substrings_and_subsequences() {
    let paths = [
        "docs/main_notes.md",
        "src/domain.rs",
        "src/main.rs",
        "src/app/remain.rs",
        "Makefile",
    ];
    assert_eq!(
        ranked(&paths, "main"),
        [
            "src/main.rs",
            "docs/main_notes.md",
            "src/domain.rs",
            "src/app/remain.rs",
        ]
    );
    assert_eq!(
        ranked(&paths, "src/"),
        ["src/main.rs", "src/domain.rs", "src/app/remain.rs"]
    );
    assert_eq!(
        ranked(&paths, "smr"),
        ["src/main.rs", "src/domain.rs", "src/app/remain.rs"]
    );
    assert_eq!(ranked(&paths, "MAKE"), ["Makefile"]);
    assert!(ranked(&paths, "zzz").is_empty());
}

#[test]
fn subsequence_span_prefers_tight_matches() {
    assert_eq!(subsequence_span("src/main.rs", "smr"), Some(10));
    assert_eq!(subsequence_span("a_b_ab", "ab"), Some(2));
    assert_eq!(subsequence_span("abc", "abc"), Some(3));
    assert_eq!(subsequence_span("abc", "cab"), None);
}

#[test]
fn index_skips_build_output_and_gitignored_names() {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["src", "target/debug", ".git", "node_modules/x", "dist"] {
        fs::create_dir_all(dir.path().join(sub)).unwrap();
    }
    fs::write(dir.path().join("src/main.rs"), "").unwrap();
    fs::write(dir.path().join("target/debug/app"), "").unwrap();
    fs::write(dir.path().join("debug.log"), "").unwrap();
    fs::write(dir.path().join("my notes.txt"), "").unwrap();
    fs::write(dir.path().join(".gitignore"), "/dist/\n*.log\n").unwrap();

    let index = MentionIndex::build(dir.path());
    let paths: Vec<&str> = index.entries.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["src/", ".gitignore", "src/main.rs"]);
}

#[test]
fn matches_are_capped() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..MAX_MATCHES + 10 {
        fs::write(dir.path().join(format!("f{i:03}")), "").unwrap();
    }
    let index = MentionIndex::build(dir.path());
    assert_eq!(index.entries.len(), MAX_MATCHES + 10);
    assert_eq!(index.rank("").len(), MAX_MATCHES);
    assert_eq!(index.rank("f0").len(), MAX_MATCHES);
    assert_eq!(index.rank("f0")[0].path, "f000");
}

/// Where the mention word around `cursor` of `input` starts and ends,
/// what is typed in it, and whether it is a channel's.
fn word(input: &str, cursor: usize) -> Option<(usize, usize, &str, bool)> {
    let word = mention_at(input, cursor)?;
    let channel = word.kind == MentionKind::Channel;
    Some((word.start, word.end, word.query, channel))
}

#[test]
fn mention_word_needs_a_blank_before_the_at() {
    assert_eq!(word("see @src/ma", 11), Some((4, 11, "src/ma", false)));
    assert_eq!(word("@", 1), Some((0, 1, "", false)));
    assert_eq!(word("mail me@host", 12), None);
    assert_eq!(word("@src/main.rs now", 3), Some((0, 12, "sr", false)));
    assert_eq!(word("@a b", 3), None);
}

#[test]
fn a_hash_word_is_a_channel_mention_only_while_it_could_be_a_slug() {
    assert_eq!(word("ask #zo", 7), Some((4, 7, "zo", true)));
    assert_eq!(word("#", 1), Some((0, 1, "", true)));
    assert_eq!(word("#rel-2 now", 3), Some((0, 6, "re", true)));
    assert_eq!(word("#Zode", 5), Some((0, 5, "Zode", true)));
    for (input, cursor) in [
        ("fix #123", 8),
        ("##", 2),
        ("# ", 2),
        ("a#b", 3),
        ("#zo.de", 6),
        ("#é", 3),
    ] {
        assert_eq!(word(input, cursor), None, "{input}");
    }
}

fn channel(id: &str, slug: &str, title: &str) -> ChannelSummary {
    ChannelSummary {
        id: id.to_string(),
        slug: slug.to_string(),
        title: title.to_string(),
        ..ChannelSummary::default()
    }
}

#[test]
fn channels_rank_by_slug_then_title_word_then_anywhere() {
    let channels = [
        channel("c1", "ops", "Night release ops"),
        channel("c2", "zode", "Zode release"),
        channel("c3", "release", "Shipping"),
        channel("c4", "pre-rel", "Staging"),
        channel("c5", "misc", "Unrelated"),
    ];
    let slugs = |query: &str| -> Vec<String> {
        (channel_matches(&channels, query).into_iter())
            .map(|c| c.path)
            .collect()
    };
    assert_eq!(slugs("rel"), ["release", "ops", "zode", "pre-rel", "misc"]);
    assert_eq!(slugs("ZO"), ["zode"]);
    assert_eq!(slugs("").len(), 5, "a bare # lists every channel");
    assert!(slugs("nothing").is_empty());
    let zode = channel_matches(&channels, "zode").remove(0);
    assert_eq!(zode.token(), "#zode");
    let picked = zode.channel.expect("a channel");
    assert_eq!(
        (picked.id.as_str(), picked.title.as_str()),
        ("c2", "Zode release")
    );
}
