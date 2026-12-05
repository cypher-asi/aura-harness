//! Identifiers found in prose by shape, and look-alikes left as words.

use super::super::identifiers::{file_path, identifier_ranges};

/// The identifiers `text` holds, as text.
fn found(text: &str) -> Vec<&str> {
    identifier_ranges(text)
        .into_iter()
        .map(|range| &text[range])
        .collect()
}

#[test]
fn each_kind_of_identifier_is_found_whole() {
    for token in [
        // Paths
        "crates/ui/aura-ui-terminal/src/lib.rs",
        "src/lib.rs:42",
        "src/lib.rs:42:7",
        "Cargo.toml",
        "README.md",
        "./scripts/x.sh",
        "../docs",
        "~/code",
        "/etc/hosts",
        ".gitignore",
        "docs/",
        "docs/design-system.md",
        // Branches
        "aura/chat-ids-rus401",
        "feature/queue_ids",
        // Commit hashes
        "6f1c3aa",
        "38dc46f276",
        "6f1c3aab2a38dc46f2766490e1d8d3a1b2c3d4e5",
        // Queue ids and PR numbers
        "q1061",
        "q10",
        "#424",
        "#12",
    ] {
        let text = format!("see {token} now");
        assert_eq!(found(&text), [token], "{text}");
    }
}

#[test]
fn surrounding_punctuation_is_trimmed() {
    for (text, token) in [
        ("merged (q1061), then", "q1061"),
        ("in src/lib.rs.", "src/lib.rs"),
        ("\"Cargo.toml\"", "Cargo.toml"),
        ("[#424]", "#424"),
        ("at 6f1c3aa:", "6f1c3aa"),
        ("edit docs/,", "docs/"),
    ] {
        assert_eq!(found(text), [token], "{text}");
    }
}

#[test]
fn several_identifiers_in_one_line_are_found_in_order() {
    let text = "q1061 landed 6f1c3aa on main from aura/x-rus401, see #424.";
    assert_eq!(found(text), ["q1061", "6f1c3aa", "aura/x-rus401", "#424"]);
    let ranges = identifier_ranges(text);
    assert_eq!(ranges[0], 0..5);
}

#[test]
fn look_alikes_stay_prose() {
    for word in [
        "and/or",
        "either/or",
        "TCP/IP",
        "1/2",
        "24/7",
        "2024/01/02",
        "w/o",
        "e.g.",
        "i.e.",
        "example.com",
        "3.14",
        "v1.2.3",
        "facade",
        "decade",
        "deadbeef",
        "1234567",
        "1e10000",
        "Q4",
        "q1",
        "#1",
        "#abc",
        "RUS386/RUS387",
        "well-known",
        "aura-ui-terminal",
        "Node.js",
        ".NET",
        "...",
        "/",
        "https://example.com/a/b",
        "it's",
        "10:30",
    ] {
        let text = format!("say {word} here");
        assert!(found(&text).is_empty(), "{word}: {:?}", found(&text));
    }
}

#[test]
fn plain_prose_has_no_identifiers() {
    let text = "The build passed after the third try, so we can merge it today.";
    assert!(found(text).is_empty());
    assert!(found("").is_empty());
    assert!(found("   ").is_empty());
}

#[test]
fn file_paths_name_a_file_and_read_its_line() {
    for (token, want) in [
        ("a.rs", Some(("a.rs", None))),
        ("src/a.rs:42", Some(("src/a.rs", Some(42)))),
        ("src/a.rs:42:7", Some(("src/a.rs", Some(42)))),
        (
            ".aura/plans/x.plan.md",
            Some((".aura/plans/x.plan.md", None)),
        ),
        ("Cargo.toml", Some(("Cargo.toml", None))),
        ("./x/y.md", Some(("./x/y.md", None))),
        ("repos/x/Makefile", Some(("repos/x/Makefile", None))),
        (".gitignore", Some((".gitignore", None))),
        ("aura/branch-rus1", None),
        ("and/or", None),
        ("crates/ui/", None),
        ("v1.2.3", None),
        ("https://x.dev/a.rs", None),
        ("Node.js", None),
        ("~/code/a.rs", None),
        ("q1061", None),
        ("6f1c3aa", None),
    ] {
        assert_eq!(file_path(token), want, "{token}");
    }
}
