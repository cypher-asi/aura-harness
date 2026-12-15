use super::*;

const PACKED: &str = "\
//! A crate.

pub use app::{
    AgentsTab, App, ChatTab, ContentRun, ContextIndicator, ContextShare, DockCell, SideScope,
    TextSlide, TitleStyle,
};
#[doc(hidden)]
pub use app::{FrameNotes, LayoutNotes};
use std::path::Path;

fn f() {}
";

#[test]
fn a_list_no_side_changed_comes_back_as_it_was() {
    let mut originals = Originals::new();
    let spread_text = spread(PACKED, &mut originals);
    assert!(
        spread_text.contains("pub use app::{AgentsTab};\npub use app::{App};"),
        "{spread_text}"
    );
    assert!(
        spread_text.contains("use std::path::Path;"),
        "{spread_text}"
    );
    assert_eq!(gather(&spread_text, &originals), PACKED);
}

#[test]
fn a_statement_with_a_comment_or_string_is_left_alone() {
    let source = "use a::{\n    // why\n    B, C,\n};\nuse d::{E, F}; // why\n";
    let mut originals = Originals::new();
    assert_eq!(spread(source, &mut originals), source);
    assert!(originals.is_empty());
}

#[test]
fn nested_lists_spread_at_the_top_only() {
    let mut originals = Originals::new();
    let spread_text = spread("pub(crate) use a::{b::{C, D}, E};\n", &mut originals);
    assert_eq!(
        spread_text,
        "pub(crate) use a::{b::{C, D}};\npub(crate) use a::{E};\n"
    );
}

#[test]
fn a_use_only_hunk_keeps_both_sides_additions_and_drops() {
    let merged = "\
fn f() {}
<<<<<<< ours
use a::{B};
use a::{X};
||||||| base
use a::{B};
use a::{C};
=======
use a::{B};
use a::{Y};
>>>>>>> theirs
";
    assert_eq!(
        settle_hunks(merged).unwrap(),
        "fn f() {}\nuse a::{B};\nuse a::{X};\nuse a::{Y};\n"
    );
}

#[test]
fn a_hunk_with_any_other_line_is_a_real_conflict() {
    let merged = "\
<<<<<<< ours
use a::{X};
fn g() { 1 }
||||||| base
fn g() {}
=======
fn g() { 2 }
>>>>>>> theirs
";
    assert_eq!(settle_hunks(merged), None);
}

fn replace(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{from}");
    text.replacen(from, to, 1)
}

#[tokio::test]
async fn names_added_and_dropped_in_one_packed_list_merge() {
    let dir = tempfile::tempdir().unwrap();
    let ours = replace(
        PACKED,
        "SideScope,\n    TextSlide",
        "SideScope,\n    SwarmView, TextSlide",
    );
    let theirs = replace(
        PACKED,
        "AgentsTab, App, ChatTab, ContentRun, ContextIndicator, ContextShare, DockCell, SideScope,",
        "AgentsTab, App, ChatTab, ClickCounter, ContentRun, ContextIndicator, DockCell, SideScope,",
    );
    let merged = merge(
        dir.path(),
        [PACKED, &ours, &theirs],
        Duration::from_secs(30),
    )
    .await
    .unwrap()
    .expect("use lists only");
    assert!(
        merged.starts_with("//! A crate.\n\npub use app::{"),
        "{merged}"
    );
    for name in ["SwarmView", "ClickCounter", "TextSlide"] {
        assert!(merged.contains(name), "{name}: {merged}");
    }
    assert!(!merged.contains("ContextShare"), "{merged}");
    assert!(
        merged.contains("#[doc(hidden)]\npub use app::{FrameNotes, LayoutNotes};"),
        "untouched lists stay: {merged}"
    );
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "temp files removed"
    );
}

#[tokio::test]
async fn a_conflict_outside_the_use_lists_is_not_settled() {
    let dir = tempfile::tempdir().unwrap();
    let ours = replace(PACKED, "fn f() {}", "fn f() { 1 }");
    let theirs = replace(PACKED, "fn f() {}", "fn f() { 2 }");
    let merged = merge(
        dir.path(),
        [PACKED, &ours, &theirs],
        Duration::from_secs(30),
    )
    .await
    .unwrap();
    assert_eq!(merged, None);
}

#[tokio::test]
async fn the_edition_is_the_crates_or_its_workspaces() {
    let top = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let path = top.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("w/Cargo.toml", "[workspace.package]\nedition = \"2024\"\n");
    write(
        "w/a/Cargo.toml",
        "[package]\nname = \"a\"\nedition.workspace = true\n",
    );
    write(
        "w/b/Cargo.toml",
        "[package]\nname = \"b\"\nedition = \"2018\"\n",
    );
    assert_eq!(
        edition(top.path(), "w/a/src/lib.rs").await.as_deref(),
        Some("2024")
    );
    assert_eq!(
        edition(top.path(), "w/b/src/x/y.rs").await.as_deref(),
        Some("2018")
    );
    assert_eq!(edition(top.path(), "loose.rs").await, None);
}
