use super::*;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

#[test]
fn attributes_mark_union_files_by_name_or_by_path() {
    let attributes = "\
# lists
*.list merge=union
repos/db/src/codes.rs merge=union
/docs/stores.md   merge=union -diff
src/other.rs merge=binary
docs/*.md text
";
    let union = UnionFiles::new(&[], Some(attributes));
    for (path, union_file) in [
        ("a.list", true),
        ("deep/down/b.list", true),
        ("repos/db/src/codes.rs", true),
        ("other/repos/db/src/codes.rs", false),
        ("docs/stores.md", true),
        ("docs/other.md", false),
        ("src/other.rs", false),
        ("codes.rs", false),
    ] {
        assert_eq!(union.matches(path), union_file, "{path}");
    }
}

#[test]
fn a_star_stays_in_its_folder_and_two_cross_folders() {
    let union = UnionFiles::new(&strings(&["lists/*.rs", "deep/**/mod.rs"]), None);
    assert!(union.matches("lists/a.rs"));
    assert!(!union.matches("lists/sub/a.rs"));
    assert!(union.matches("deep/x/y/mod.rs"));
    assert!(!union.matches("deep/x/y/lib.rs"));
}

#[test]
fn nothing_named_nothing_matched() {
    assert!(UnionFiles::none().is_empty());
    assert!(!UnionFiles::none().matches("CHANGELOG.md"));
    let bad = UnionFiles::new(&strings(&["[", ""]), Some("# only a comment\n\n"));
    assert!(bad.is_empty(), "invalid and empty patterns are skipped");
}

#[test]
fn the_queue_config_names_union_files() {
    let text = "target = \"main\"\nunion = [\"docs/stores.md\", \"*.list\"]\n";
    assert_eq!(
        crate::config::union_in(text),
        strings(&["docs/stores.md", "*.list"])
    );
    assert!(crate::config::union_in("target = \"main\"\n").is_empty());
    assert!(crate::config::union_in("not toml [").is_empty());
}
