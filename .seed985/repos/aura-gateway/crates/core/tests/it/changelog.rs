//! The gateway's own changelog: every fragment in `repos/aura-gateway/changelog.d/`
//! starts with a `### ` title, and none repeats an entry already under
//! `[Unreleased]` in `repos/aura-gateway/CHANGELOG.md`, which a release would then
//! list twice.
//!
//! The harness checks the same rule for both projects
//! (`aura changelog --check`, its `changelog_fragments` test), but a
//! change to the gateway alone runs only the gateway's checks. This test
//! runs with them, so the merge queue catches such an entry either way.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// What is wrong with the fragments in `dir` for `changelog`: one line
/// per problem, none when they can go in.
fn problems(changelog: &str, dir: &Path) -> Vec<String> {
    let Some(after) = changelog
        .split_once("\n## [Unreleased]")
        .map(|(_, after)| after)
    else {
        return vec!["no `## [Unreleased]` heading".to_string()];
    };
    let unreleased = after.split("\n## ").next().unwrap_or(after);
    let known: HashSet<String> = titles(unreleased).collect();
    let mut found = Vec::new();
    for path in fragments(dir) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        if !text.trim().starts_with("### ") {
            found.push(format!("{name} must start with a `### ` title"));
        }
        for title in titles(&text) {
            if known.contains(&title) {
                found.push(format!("{name}: \"{title}\" is already under [Unreleased]"));
            }
        }
    }
    found
}

/// The fragments in `dir`: its `.md` files but the README.
fn fragments(dir: &Path) -> Vec<PathBuf> {
    let Ok(listed) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = listed
        .map(|item| item.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "md")
                && path.file_name().is_some_and(|name| name != "README.md")
        })
        .collect();
    paths.sort();
    paths
}

/// The `### ` titles in `text`, lower-cased with whitespace runs made one
/// space, as the harness's check compares them.
fn titles(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines()
        .filter_map(|line| line.strip_prefix("### "))
        .map(|title| {
            title
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .filter(|title| !title.is_empty())
}

#[test]
fn no_gateway_changelog_entry_is_both_in_a_fragment_and_in_the_changelog() {
    let gateway = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let changelog = std::fs::read_to_string(gateway.join("CHANGELOG.md")).unwrap();
    let found = problems(&changelog, &gateway.join("changelog.d"));
    assert!(
        found.is_empty(),
        "gateway changelog fragments: {}\n\nDelete the entry from gateway/CHANGELOG.md and keep \
         the fragment, then run `aura changelog --project gateway --check`.",
        found.join("; ")
    );
}

#[test]
fn a_duplicate_or_untitled_fragment_is_found() {
    let dir = std::env::temp_dir().join(format!("gateway-changelog-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("README.md"), "How\n").unwrap();
    std::fs::write(dir.join("a.md"), "### Kimi   replay\n\n- x\n").unwrap();
    std::fs::write(dir.join("b.md"), "- no title\n").unwrap();
    std::fs::write(dir.join("c.md"), "### New\n").unwrap();
    let changelog = "# Changelog\n\n## [Unreleased]\n\n### Kimi replay\n\n## [0.1.0]\n\n### New\n";
    let found = problems(changelog, &dir);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        found,
        [
            "a.md: \"kimi replay\" is already under [Unreleased]",
            "b.md must start with a `### ` title",
        ],
        "an entry of an older release is no duplicate"
    );
}
